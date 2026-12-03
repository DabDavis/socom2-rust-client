//! The send side (lane netsend, N2's second half): one console's outgoing datagrams generated from what its game
//! handed the network and what came in, held to the record byte for byte.
//!
//! What goes out is made in three layers, each from the decomp:
//! - **the game's**: an object's fields due and changed (DME's `func_0061A488` at each `NetUpdate`, the record's
//!   `field out` line: ids and bytes) become one update record, `00 03 class n index` + the pairs; its message class is
//!   the OR of the fields' schedule flags ([`SCHEDULES`], fts_remote.cpp's LAN set). An application message (`msg out`)
//!   is `02 type` + its bytes, class 64; a queued one (`zNetSendApplicationMessage(.., false)`) goes to RT when the next
//!   `zNetUpdate` starts (its step 1, before the receive and the object sends).
//! - **DME -> RT** (`func_00615660`, `func_0063A618`): the class becomes RT's type (`func_0061D478`: 0x10 sequenced 2,
//!   0x40 reliable 4, 0x80 the flush-now bit 1); every peer whose p2p entry is up gets it.
//! - **RT** (rt_udp.c): `func_0063E928` appends a payload to the first queued datagram not yet sent whose type's low
//!   three bits match and that has room (1438 bytes) -- for a sequenced one the LAST such -- unless the type has bit 1;
//!   else it queues a new datagram, a reliable one taking the connection's next reliable sequence (`func_0063F948`).
//!   A received reliable datagram queues an ack (`func_00641B08`: 0x20, its flags byte and sequence -- an unreliable
//!   payload queued after it joins it, its type's low bits being 0 too); a received ack takes the acked datagram out of
//!   the ring (`func_00641308`). The flush (`func_006400A8`) sends each datagram not yet sent in ring order, sealing it
//!   (`KM_Encrypt`, the connection's RC key; the key exchange's under the software key), keeps a reliable one until
//!   acked and resends it when its retransmit timer runs out.
//! - **DME's pings** (`func_0061BEE8`): every 3 s of net time each connected client is pinged with this update's
//!   `CurrentNetTime`; a request is answered (`func_0061E300`) with the time as the update found it (the receive runs
//!   before the clock is advanced) and the request's slot.
//!
//! Taken from the record, and why (each counted by [`Report::taken`]):
//! - **when RT's flush runs**: `func_006400A8` sends when 30 ms of RT's clock have passed since the last send (or a
//!   bit-1 datagram is queued); RT's clock on the port is the virtual clock, moved by every clock read the game makes,
//!   which the record does not hold. The record's `rt_comm_send_to` lines are the sends; the generator decides WHAT
//!   each is. Likewise a retransmission (the timer is `nRto * sends`, the RTT estimate the same clock's).
//! - **the random words**: the session id, each connection's first reliable sequence and the RC keys
//!   (`func_0063DCE8`, `KM_CreateRandomRCKey`: rt_mt.c's MT19937). Its seed is the platform's
//!   (`setNewSeed_platform`: the RT time stamp, the time string, the EE timers' counts -- on the port the virtual
//!   clock and `z_ee_seed_word`), none of it recorded, and the wire shows ~18 of the 624 consecutive outputs that
//!   would give MT's state back -- the RSA key pairs draw an unknown number between them. So the key exchange's
//!   datagrams (`func_00640940`/`func_00640B70`: which key is answered depends on the comparison of keys nobody
//!   recorded the making of) are taken whole, and the first reliable sequence of a connection with them.
//! - **the unconnected datagrams** (the voice library's on shared slot 1, the LAN lobby's): made by the libraries' own
//!   state machines, whose inputs the record does not hold. (lane n12) On the HOST (the end that receives a
//!   connection's first key) DME's and rt_p2p's own records are made too ([`crate::client::Client::host`]): rt_p2p's
//!   Info and tag, the connect's StreamAnnounce+ClientConnects+ClientState (its voice info's word the record's), the
//!   ClientStates, JoinAccept and the delay value, the ClientUpdates (NetClientJoins', the tag callback's), the full
//!   updates of its objects (their bytes the record's: the game's); (lane n13) an ObjectFree (`NetFreeObject` on an object
//!   it made: [`crate::client::Client::free`]), its instant the record's.
//!   (lane n11) On the JOINER (the end that
//!   sends a connection's first key) DME's and rt_p2p's own records are MADE ([`crate::client`]): the tags, the
//!   ready, the connect's StreamAnnounce+ClientConnects+ClientState, the join's announcement, the ClientStates and
//!   ClientUpdates, the full updates of the objects it made. What stays the record's there: the bytes the sender
//!   never writes (carried, [`Report::opaque_carried`]), the ClientConnects' RSA public key (the RNG's), the instants
//!   of the game's calls (`zNetJoin`, `zNetCreateObject`, `NetSetMyClientObject`: [`Report::instants`]) and, unless
//!   the caller hands them in ([`Sender::objects`], [`Sender::set_object`] with [`Sender::own_fields`]), the objects'
//!   bytes. Where RT's flush cut what DME queued is the record's (`fit`: a datagram the record shows ending at one of
//!   its records is cut there, one it shows longer takes the next queued) -- the 30 ms of RT's clock again. The
//!   records' dispatch to DME comes after RT's reads and their acks' flush (`dispatch`).
//! - **the object filter**: an update before the peer has had any object update is not sent to it (DME's per-object
//!   filter, `func_0061A328`, the game's, decides; the record shows the first update the peer is sent).
//!
//! Held by `tests/send.rs` over lane netjoin's and netkill2's records: every datagram each instance sends is generated
//! and equal to the record's, none diverging. Controls run in the lane: the immediate flush on one field of RT's clock
//! (1,581 divergences), an ack queued at the ring's head instead of its tail (328). Not exercised by the records: the
//! sequenced type's "the last match" (no datagram is type 2 alone), a ring past 1438 bytes; the retransmissions
//! (20 in the set, one an instance) are taken, their timer being RT's clock.
//!
//! Everything else -- each datagram's header (flags, the shared byte, length, session id, sequence), which payloads
//! share a datagram, every update and application record, every ack, every ping, the seal and its trailer -- is
//! generated and compared.

use crate::crypt::{self, KeyClass, KeyPair, RcKey};
use crate::dme::{self, Dme, FullUpdate, Record};
use crate::p2p;
use crate::record::{self, Dir, Event, Line};
use crate::rt::{self, Body, Session};
use crate::schema;
use std::collections::{BTreeMap, VecDeque};

/// The largest payload a queued datagram grows to: `pUdp->nMaxPacket`, (lane n18) 512 -- DME's `func_00616C98` opens rt_p2p
/// with `field_08 = 512`, which rt_p2p hands rt_udp as `nMaxPacket` (rt_udp.c:373's 1438 is only the default for 0).
/// The joiner's 7803 (144 + 498 bytes) goes as two datagrams by it; no datagram of the records is longer than 525.
pub const MAX_PACKET: usize = 512;

/// A field's broadcast schedule, the LAN set (fts_remote.cpp:516-526): `rate` ms of DME's net time between sends
/// (strictly more: `pnSent + nInterval >= CurrentNetTime` holds it back), the change it needs (`None`: any; a
/// threshold; or the position's compare function), and the flags it ORs into the update's message class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Schedule {
    pub rate: u32,
    pub change: Change,
    pub flags: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Any,
    Delta(f32),
    /// `func_002BD270` (the position's compare)
    Compare,
}

const POS: Schedule = Schedule { rate: 200, change: Change::Compare, flags: 0 };
const ROT: Schedule = Schedule { rate: 100, change: Change::Delta(0.05), flags: 0 };
const FLAGS: Schedule = Schedule { rate: 200, change: Change::Any, flags: 0 };
const FLAGS64: Schedule = Schedule { rate: 200, change: Change::Any, flags: 64 };
const FLASH: Schedule = Schedule { rate: 50, change: Change::Any, flags: 0 };
const FLASH80: Schedule = Schedule { rate: 50, change: Change::Any, flags: 80 };
const GPOS: Schedule = Schedule { rate: 100, change: Change::Delta(5.0), flags: 0 };
const GVEL: Schedule = Schedule { rate: 100, change: Change::Delta(0.1), flags: 0 };

/// Each class's fields' schedules, in registration order (fts_net_seal.cpp:499-536 -- `func_002BD1E0` the position,
/// `..160` flags, `..120` flags64, `..0E0` flash, `..0A0` flash80 --, fts_net_persona.cpp:365-376,
/// fts_net_blather.cpp:87, fts_net_grenade.cpp:145-148, fts_net_game.cpp:278-292, fts_net_bomb.cpp:224-227,
/// fts_net_platform.cpp:180-185). The getters answer the LAN set while the LAN lobby is up, as it is when they
/// register (the records' updates carry 64 and 80).
pub const SCHEDULES: [&[Schedule]; 7] = [
    &[
        POS, POS, POS, FLAGS, FLASH, FLASH, FLASH, FLASH, FLASH, FLASH, FLAGS, FLAGS, FLAGS, FLAGS, FLAGS, FLAGS, FLAGS,
        FLAGS64, FLAGS64, FLAGS64, FLAGS64, FLAGS64, FLAGS64, FLASH80, FLASH, FLASH, FLAGS, FLAGS64, FLAGS64, FLAGS64,
        FLAGS64, FLAGS, FLASH80, FLAGS64, FLAGS64, FLASH80, FLASH80,
    ],
    &[FLASH80, FLASH80, FLASH, FLASH, FLASH80, FLASH, FLASH80, FLASH, FLASH80, FLASH80, FLASH, FLASH],
    &[FLASH],
    &[GPOS, GVEL, FLASH80, FLAGS64],
    &[
        FLAGS64, FLASH80, FLAGS64, FLAGS64, FLASH80, FLASH80, FLASH80, FLASH80, FLASH80, FLASH80, FLASH80, FLASH80,
        FLASH80, FLASH80, FLASH80,
    ],
    &[GPOS, FLASH80, FLASH80, FLASH80],
    &[ROT, ROT, FLASH, FLASH, FLASH, FLASH],
];

/// `func_0061D478`: DME's message class as RT's type bits.
pub fn rt_type(class: u8) -> u8 {
    let mut t = 0;
    if class & 0x10 != 0 {
        t = 2;
    }
    if class & 0x40 != 0 {
        t |= 4;
    }
    if class & 0x80 != 0 {
        t |= 1;
    }
    t
}

/// The field ids of an update's pairs, cut by the class's registration.
pub fn update_fields(class: u8, pairs: &[u8]) -> Option<Vec<(u8, std::ops::Range<usize>)>> {
    let c = schema::class(class)?;
    let mut out = Vec::new();
    let mut o = 0;
    while o < pairs.len() {
        let id = pairs[o];
        let n = c.fields.get(id as usize)?.bytes();
        if o + 1 + n > pairs.len() {
            return None;
        }
        out.push((id, o + 1..o + 1 + n));
        o += 1 + n;
    }
    Some(out)
}

/// An update's message class: the OR of its fields' schedule flags (`*pnMsgClass |= pField->bFlags`).
pub fn update_class(class: u8, pairs: &[u8]) -> Option<u8> {
    let sched = SCHEDULES.get(class as usize)?;
    let mut c = 0;
    for (id, _) in update_fields(class, pairs)? {
        c |= sched.get(id as usize)?.flags;
    }
    Some(c)
}

/// One datagram in a connection's send ring.
#[derive(Clone, Debug)]
struct Queued {
    /// The header's type as queued (0x40 a connection's, 0x20 an ack; 0x80 is the seal's, added at the send).
    ty: u8,
    shared: u8,
    seq: u32,
    payload: Vec<u8>,
    /// Sends so far (the ring's `sent.nType`); the bytes last sent.
    sent: u32,
    last: Vec<u8>,
    /// Records in it the generator took from the record rather than made.
    taken: usize,
    /// A flush has begun sending it: nothing more joins it.
    closed: bool,
    /// (lane n11) Byte ranges of the payload not made here ([`crate::client::OPAQUE`]: never written by the sender;
    /// else a part taken), filled from the record's datagram at the send.
    holes: Vec<(std::ops::Range<usize>, &'static str)>,
}

#[derive(Debug, Default)]
struct Conn {
    id: u32,
    /// The next reliable sequence (`nSeqRel`), once the connection's first is seen.
    seq_rel: Option<u32>,
    /// The RC keys this end holds for the peer, as exchanged: the one it seals with is the greatest
    /// (`func_0062FDD8` keeps the greater).
    keys: Vec<RcKey>,
    ring: Vec<Queued>,
    /// Whether the peer has been sent an object update (DME's object filter: see the module's notes).
    objects: bool,
    /// Ping requests received and not answered: their slots.
    pings: VecDeque<u8>,
    /// Whether this end has a key of its own for the peer yet (KM's: made with the connection, first seen sent).
    own: bool,
    /// The field of the last send on the connection (RT's `tLastSend`, by the field: see `enqueue`).
    last_send: Option<u32>,
    /// (lane n11) A key datagram has come in on it (the end that sent the first key connects: the joiner).
    key_in: bool,
}

/// (lane n36) A send equal to the record's but for the bytes the sender never writes (`rt::Datagram::masked`).
pub const MASKED: &str = "generated (equal with the never-written bytes masked)";

/// What a run of one instance's record came to.
#[derive(Debug, Default)]
pub struct Report {
    /// Datagrams the record shows this instance sending.
    pub out: usize,
    /// Of them, generated byte-exact with nothing taken.
    pub derived: usize,
    /// Of them, generated byte-exact with a part taken (by what).
    pub taken: BTreeMap<&'static str, usize>,
    /// Datagrams generated and compared, the derived among them, by what they carry.
    pub by_kind: BTreeMap<String, (usize, usize)>,
    /// Object updates the record shows the game making, and of them those never sent (before the peer's first).
    pub updates: usize,
    pub updates_unsent: usize,
    /// The generated stream's departures from the record, in order (the first is the one that matters).
    pub divergences: Vec<String>,
    /// (lane n11) Records DME's and rt_p2p's own state machines made ([`crate::client`]), by kind; bytes of them the
    /// sender never writes, carried from the record; the game's calls whose instants the record gave (its sends: no
    /// game-level line marks them), by call.
    pub made: BTreeMap<&'static str, usize>,
    pub opaque_carried: usize,
    /// (lane n11) This client's own objects' field updates: made by DME's pass over the caller's bytes, the record's,
    /// equal.
    pub own_fields: (usize, usize, usize),
    pub instants: BTreeMap<&'static str, usize>,
    /// The schedule check: fields sent, and those sent sooner than their rate allows (should be none); the least
    /// gap seen, in ms of net time, per rate.
    pub fields_sent: usize,
    pub schedule_early: Vec<String>,
    pub least_gap: BTreeMap<u32, u32>,
    /// (lane n17) Sends placed by the clock model ([`Event::Flush`]), those whose datagram reaches the wire at the
    /// record's field, and the first that do not.
    pub flush: (usize, usize),
    pub flush_differ: Vec<String>,
}

impl Report {
    fn take(&mut self, what: &'static str) {
        *self.taken.entry(what).or_default() += 1;
    }
}

fn kinds(d: &rt::Datagram) -> String {
    let mut k: Vec<String> = d.kinds().into_iter().map(|(k, _)| k).collect();
    k.dedup();
    k.join("+")
}

/// Whether the generator takes a record of this kind from the record (DME's own, rt_p2p's): see the module's notes.
fn untraced(r: &Record) -> bool {
    match r {
        Record::Dme(Dme::FieldUpdate(_)) | Record::Dme(Dme::Ping(_)) => false,
        Record::Dme(_) => true,
        Record::App(_) => false,
    }
}

/// (lane n11) What a read hands up to rt_p2p and DME (their dispatch: [`Sender::dispatch`]).
enum Up {
    KeyAcked,
    P2p(p2p::Msg),
    Dme(u8, Record),
}

/// (lane n11) The kinds a joiner's [`crate::client::Client`] makes; (lane n12) a session master's also its JoinAccept
/// and delay value.
fn made_here(r: &Record, host: bool) -> bool {
    matches!(
        r,
        Record::Dme(
            Dme::ClientState(_)
                | Dme::StateReply(_)
                | Dme::ClientUpdate(_)
                | Dme::ClientConnects(_)
                | Dme::StreamAnnounce(_)
                | Dme::FullUpdate(_)
                | Dme::ObjectFree(_)
        )
    ) || host && matches!(r, Record::Dme(Dme::JoinAccept(_) | Dme::WorldValue(_)))
}

/// The seal RT puts on a payload (`func_006400A8`): none on an empty one; the key exchange's under the title's
/// software key (its own RC key held off while it is sealed); else the connection's RC key.
fn seal(sw: &KeyPair, key: Option<&RcKey>, flags: u8, shared: u8, payload: &[u8]) -> Option<(u8, Vec<u8>, Option<u32>)> {
    if payload.is_empty() {
        return Some((flags, Vec::new(), None));
    }
    let exchange = shared & 0x80 != 0 && flags & 0x40 != 0 && payload.len() == 64;
    let class = if exchange { KeyClass::Software } else if key.is_some() { KeyClass::Peer } else { KeyClass::Software };
    let t = crypt::trailer(class, payload);
    let mut p = payload.to_vec();
    match class {
        KeyClass::Software => p = crypt::rsa_seal(&sw.modulus, &p),
        _ => crypt::rc_encrypt(key?, t, &mut p),
    }
    Some((flags | 0x80, p, Some(t)))
}

fn bytes(flags: u8, shared: u8, id: u32, seq: u32, payload_len: usize, body: &[u8], trailer: Option<u32>) -> Vec<u8> {
    let mut out = vec![flags, shared];
    out.extend_from_slice(&(payload_len as u16).to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(body);
    if let Some(t) = trailer {
        out.extend_from_slice(&t.to_le_bytes());
    }
    out
}

/// One instance's generator.
pub struct Sender {
    sw: KeyPair,
    /// Decodes the record's datagrams (in and out), for what is taken and for the report.
    rec: Session,
    conns: BTreeMap<String, Conn>,
    /// Application messages queued for the next `zNetUpdate`.
    app: Vec<(i32, Vec<u8>, u8)>,
    /// Inside a `zNetUpdate` (from its first event to its `time net` line).
    in_update: bool,
    last_time: u32,
    /// DME's ping slots in use (`data_0067B7B8[i].pfnCallback`) and the 3-second timer's last round
    /// (`data_00651184`).
    ping_slots: [bool; 32],
    ping_round: u32,
    field: u32,
    pub report: Report,
    /// (lane n10) What this console puts on the wire at each send, when asked for (`Some`): the live harness's
    /// datagrams (`ui/examples/vlan_join.rs`).
    pub wire: Option<Vec<Wire>>,
    /// The bytes the last send generated (a divergence's own, for [`Wire`]).
    last_gen: Option<Vec<u8>>,
    /// (lane n11) The joiner's DME client and rt_p2p table, made when this console connects (it sends a
    /// connection's first key): its own records made rather than taken. `None` on the host (taken there).
    pub client: Option<crate::client::Client>,
    /// (lane n11) Objects the game made, handed in by the caller before their first send (class, name, bytes, the
    /// net time of the call -- `None`: the last update's): the record's taken otherwise ([`crate::client::GAME_DATA`],
    /// the call's net time the full update's).
    pub objects: Vec<(u8, Vec<u8>, Vec<u8>, Option<i32>)>,
    /// (lane n11) The peer's DME client index (its ClientConnects').
    peer_client: u8,
    /// (lane n11) The record's next sends (the game's objects made at one call, when they are the record's).
    ahead: Vec<Line>,
    /// (lane n11) The caller keeps this client's objects' bytes ([`Sender::set_object`]): their field updates are DME's
    /// pass over them (`func_0061A488`), the record's `field out` lines for them the comparison.
    pub own_fields: bool,
    /// (lane n21) Objects of this class made by the game's calls are this side's (their first bytes the record's full
    /// update's, laid over by [`Sender::set_field`]): the play's own SEAL.
    pub own_class: Option<u8>,
    /// (lane n21) Only objects of this class are passed as own (past the front end: the SEAL, not the persona).
    pub own_only: Option<u8>,
    /// (lane n29) Classes passed as own besides [`Sender::own_only`]'s: the objects [`Sender::create_unconnected`] made.
    own_extra: Vec<u8>,
    /// (lane n29) Objects made with no connection up (the new session master's game object after its one peer left):
    /// DME's object pass takes them whole at the next update with no one to send to ([`Sender::own_pass`]).
    unconnected: Vec<u16>,
    /// (lane n22) A played round (this side's own SEAL): a record send this side made nothing for sends nothing (the
    /// record's bytes, its SEAL's places, never reach the peer).
    pub play: bool,
    /// (lane n14) RT's generator seeded as DME seeds it (`func_00616820`'s `setNewSeed`: `census::Census::dme_seed`
    /// from the clock): this end's first key datagram is then MADE -- the end that connects draws its RC key
    /// (`KM_CreateRandomRCKey`, 16 words), the session id, a word the datagram does not carry and the first
    /// reliable sequence; the end that accepts draws that word, the sequence, then the key -- sealed under the
    /// software key.
    pub mt: Option<crate::mt::Mt>,
    /// (lane n14) Our objects the update's field pass has run over (by index).
    own_passed: Vec<u16>,
    own_made: Vec<(u16, u8, u8, Vec<u8>)>,
    own_want: Vec<(u16, u8, u8, Vec<u8>)>,
    /// (lane n11) What the records read in this update made, queued when the reads are done.
    pending: Vec<(String, Vec<Up>)>,
    /// (lane n17) RT's flush in this update is the clock model's ([`Event::Flush`]): a payload queued never closes the
    /// ring by the two-field rule (only a send does).
    pub gate_model: bool,
    /// (lane n17) This console's RSA public key ([`crate::lint`]): handed to the DME client it makes.
    pub rsa_public: Option<[u8; 64]>,
}

/// (lane n10) One datagram this console sends, as the generator has it: the record's line (its field, addresses), the
/// bytes that go out, and how they were come by -- "generated" (made, nothing taken), "DIVERGED" (made, and not the
/// record's: the generated bytes), or the reason a part was taken (`Report::taken`'s names: the record's bytes).
#[derive(Clone, Debug)]
pub struct Wire {
    pub line: Line,
    pub bytes: Vec<u8>,
    pub how: &'static str,
}

impl Sender {
    pub fn new(sw: KeyPair) -> Self {
        let rec = Session::new(sw.clone());
        Sender { sw, rec, conns: BTreeMap::new(), app: Vec::new(), in_update: false, last_time: 0, ping_slots: [false; 32], ping_round: 0, field: 0, report: Report::default(), wire: None, last_gen: None, client: None, objects: Vec::new(), peer_client: 0, ahead: Vec::new(), pending: Vec::new(), own_fields: false, own_class: None, own_only: None, own_extra: Vec::new(), unconnected: Vec::new(), play: false, own_passed: Vec::new(), own_made: Vec::new(), own_want: Vec::new(), mt: None, gate_model: false, rsa_public: None }
    }

    fn key(&self, peer: &str) -> Option<RcKey> {
        let c = self.conns.get(peer)?;
        c.keys.iter().copied().max_by(|a, b| crypt::key_order(a, b))
    }

    fn emit(&self, peer: &str, q: &Queued) -> Option<Vec<u8>> {
        let c = self.conns.get(peer)?;
        let key = self.key(peer);
        let (flags, body, t) = seal(&self.sw, key.as_ref(), q.ty, q.shared, &q.payload)?;
        Some(bytes(flags, q.shared, c.id, q.seq, q.payload.len(), &body, t))
    }

    /// `func_0063E928`: a payload of type `ty` (DME's class turned RT's) to the connection's ring.
    fn enqueue(&mut self, peer: &str, ty: u8, payload: Vec<u8>, taken: usize) {
        self.enqueue_holes(peer, ty, payload, taken, Vec::new());
    }

    /// (lane n11) The records DME's and rt_p2p's own state machines made ([`crate::client`]), queued in order.
    fn enqueue_gen(&mut self, peer: &str, outs: Vec<crate::client::Out>) {
        for o in outs {
            *self.report.made.entry(o.what).or_default() += 1;
            self.enqueue_holes(peer, o.ty, o.payload, 0, o.holes);
        }
    }

    fn enqueue_holes(&mut self, peer: &str, ty: u8, payload: Vec<u8>, taken: usize, holes: Vec<(std::ops::Range<usize>, &'static str)>) {
        let field = self.field;
        let Some(c) = self.conns.get_mut(peer) else { return };
        Self::place(c, ty, payload, taken, holes);
        // func_0063E928 ends in the flush (func_006400A8), which sends at once when more than 30 ms of RT's clock
        // have passed since the connection's last send, or a bit-1 datagram waits: everything queued goes, and a
        // payload queued after it starts a datagram of its own. RT's clock is not recorded: 30 ms is read as two
        // fields (16.7 ms each) since the last send the record shows. Measured over the reference records (lane
        // netsend): one field gives 1,581 divergences, two and three none -- the records do not separate those.
        if !self.gate_model && (ty & 1 != 0 || c.last_send.is_none_or(|f| field >= f + 2)) {
            c.last_send = Some(field);
            for q in c.ring.iter_mut().filter(|q| q.ty != 0xFF) {
                q.closed = true;
            }
        }
    }

    fn place(c: &mut Conn, ty: u8, payload: Vec<u8>, taken: usize, holes: Vec<(std::ops::Range<usize>, &'static str)>) {
        if ty & 1 == 0 {
            let mut found: Option<usize> = None;
            for (i, q) in c.ring.iter().enumerate() {
                if q.sent != 0 || q.closed || q.ty == 0xFF {
                    continue;
                }
                if found.is_some() && ty & 2 != 0 && q.ty & 2 != 0 {
                    found = None;
                }
                if q.ty & 7 == ty & 7 && found.is_none() && q.payload.len() + payload.len() <= MAX_PACKET {
                    found = Some(i);
                }
            }
            if let Some(i) = found {
                let at = c.ring[i].payload.len();
                c.ring[i].holes.extend(holes.into_iter().map(|(r, w)| (r.start + at..r.end + at, w)));
                c.ring[i].payload.extend_from_slice(&payload);
                c.ring[i].taken += taken;
                return;
            }
        }
        let seq = if ty & 4 != 0 {
            let s = c.seq_rel.unwrap_or(0);
            if let Some(n) = c.seq_rel.as_mut() {
                *n = n.wrapping_add(1);
                if *n == 0 {
                    *n = 1;
                }
            }
            s
        } else {
            0
        };
        c.ring.push(Queued { ty: ty | 0x40, shared: 0, seq, payload, sent: 0, last: Vec::new(), taken, closed: false, holes });
    }

    fn app_flush(&mut self) {
        for (to, rec, class) in std::mem::take(&mut self.app) {
            let _ = to; // two consoles: every peer is the one addressed
            let peers: Vec<String> = self.conns.keys().cloned().collect();
            for p in peers {
                self.enqueue(&p, rt_type(class), rec.clone(), 0);
            }
        }
    }

    fn update_starts(&mut self) {
        if !self.in_update {
            self.in_update = true;
            self.app_flush();
        }
    }

    /// (lane n34) Whether `e` would start an update (zNetUpdate's start, where the application messages queued since the
    /// last one are handed to DME): the first receive, connected send, model flush or field update after a `time net`.
    /// A caller putting its own queued messages in (`MsgOut` with `now` false) must do it before this event, or they
    /// wait a whole update (ckl1's 13082: the receive started it, the Hit went out at 13089, not 13083).
    pub fn starts_update(&self, e: &Event, outs: &VecDeque<Line>) -> bool {
        !self.in_update
            && match e {
                Event::Recv { .. } | Event::Flush { .. } | Event::FieldOut { .. } => true,
                Event::Send { .. } => outs.front().is_some_and(|l| l.bytes.len() >= 8 && l.bytes[4..8] != [0, 0, 0, 0]),
                _ => false,
            }
    }

    /// One event of the record, in order; `next_time` is the `time net` this update ends with (a ping request's time).
    pub fn event(&mut self, e: &Event, outs: &mut VecDeque<Line>, ins: &mut VecDeque<Line>, next_time: Option<u32>) {
        let next_time = next_time.unwrap_or(self.last_time);
        self.field = e.field();
        if matches!(e, Event::TimeNet { .. } | Event::FieldOut { .. } | Event::MsgOut { .. }) {
            self.dispatch();
        }
        match e {
            Event::TimeNet { time, .. } => {
                self.own_pass(*time, u16::MAX);
                self.own_check(e.field());
                self.last_time = *time;
                self.in_update = false;
            }
            Event::MsgOut { ty, class, to, now, data, .. } => {
                let mut rec = vec![2, *ty];
                rec.extend_from_slice(data);
                self.app.push((*to, rec, *class));
                if *now {
                    self.app_flush();
                }
            }
            Event::FieldOut { index, class, n, pairs, .. } => {
                self.update_starts();
                // (lane n11) an object of this client's whose bytes the caller keeps: the record's line is the
                // comparison, the update DME's own pass over the caller's bytes
                self.own_pass(next_time, index.wrapping_add(1));
                if self.own_fields && self.client.as_ref().is_some_and(|c| c.objects.iter().any(|o| o.index == *index && !o.taken && (self.own_only.is_none_or(|k| k == o.class) || self.own_extra.contains(&o.class)))) {
                    self.own_want.push((*index, *class, *n, pairs.clone()));
                    return;
                }
                self.report.updates += 1;
                // (lane n35) an object of this client's sent as the record has it (not this side's yet): the copy DME's pass
                // compares kept in step, so it can become this side's later without resending what the record sent
                if let Some(cl) = self.client.as_mut() {
                    cl.record_sent(*index, pairs, next_time);
                }
                let mut rec = vec![0, 3, *class, *n];
                rec.extend_from_slice(&index.to_le_bytes());
                rec.extend_from_slice(pairs);
                let Some(mc) = update_class(*class, pairs) else {
                    self.report.divergences.push(format!("field {}: an update the schema cannot cut", e.field()));
                    return;
                };
                let peers: Vec<String> = self.conns.keys().cloned().collect();
                let mut sent = false;
                for p in peers {
                    if self.conns[&p].objects {
                        self.enqueue(&p, rt_type(mc), rec.clone(), 0);
                        sent = true;
                    } else {
                        // held for the send's check: the first update the peer is shown opens it
                        self.conns.get_mut(&p).unwrap().ring.push(Queued {
                            ty: 0xFF,
                            shared: mc,
                            seq: 0,
                            payload: rec.clone(),
                            sent: 0,
                            last: Vec::new(),
                            taken: 0,
                            closed: false,
                            holes: Vec::new(),
                        });
                        sent = true;
                    }
                }
                if !sent {
                    self.report.updates_unsent += 1;
                }
            }
            Event::Recv { n, .. } => {
                self.update_starts();
                if *n == 0 {
                    return;
                }
                let Some(l) = ins.pop_front() else { return };
                self.receive(&l);
            }
            Event::Send { field, dst, n } => {
                // the voice library and the lobby send outside zNetUpdate (unconnected: no session id)
                if outs.front().is_some_and(|l| l.bytes.len() >= 8 && l.bytes[4..8] != [0, 0, 0, 0]) {
                    self.update_starts();
                }
                let Some(l) = outs.pop_front() else {
                    self.report.divergences.push(format!("field {field}: a send the record shows no datagram for"));
                    return;
                };
                if l.bytes.len() != *n || !l.dst.starts_with(dst.as_str()) {
                    self.report.divergences.push(format!("field {field}: the send ({dst}, {n}) is not the next out line"));
                }
                self.ahead = outs.iter().take(24).cloned().collect();
                self.send(&l, next_time, None);
            }
            Event::Flush { field } => {
                // (lane n17) the model's send: the record's next connected datagram is the comparison (its field the
                // check of the instant), what goes out the ring's
                self.update_starts();
                let Some(i) = outs.iter().position(|l| l.bytes.len() >= 8 && l.bytes[4..8] != [0, 0, 0, 0]) else {
                    self.report.divergences.push(format!("field {field}: the model's send has no connected datagram in the record"));
                    return;
                };
                let l = outs.remove(i).unwrap();
                self.report.flush.0 += 1;
                if l.field == field + 1 {
                    self.report.flush.1 += 1;
                } else if self.report.flush_differ.len() < 8 {
                    self.report.flush_differ.push(format!("the model's send at field {field} is the record's at {}", l.field - 1));
                }
                self.ahead = outs.iter().take(24).cloned().collect();
                self.send(&l, next_time, Some(field + 1));
            }
            Event::Datagram(_) => {}
        }
    }

    fn receive(&mut self, l: &Line) {
        let peer = l.peer().to_string();
        let Ok(d) = self.rec.decode(&peer, &l.bytes) else { return };
        if d.id == 0 {
            return; // unconnected: the lobby's, the voice library's
        }
        let c = self.conns.entry(peer.clone()).or_insert_with(|| Conn { id: d.id, ..Conn::default() });
        if c.id == 0 {
            c.id = d.id;
        }
        let mut made = Vec::new();
        match &d.body {
            Body::Key(k) => {
                // (lane n12) the end that receives a connection's first key is the session master: its DME and
                // rt_p2p records are made here from now on (`Client::host`)
                if !c.key_in && !c.own && self.client.is_none() {
                    let addr = |s: &str| -> ([u8; 4], u16) {
                        let (ip, port) = s.split_once(':').unwrap_or((s, "0"));
                        let mut a = [0u8; 4];
                        for (x, p) in a.iter_mut().zip(ip.split('.')) {
                            *x = p.parse().unwrap_or(0);
                        }
                        (a, port.parse().unwrap_or(0))
                    };
                    let ((me, port), (_, pport)) = (addr(&l.dst), addr(&l.src));
                    let pip = l.src.split_once(':').map_or(l.src.as_str(), |x| x.0).to_string();
                    let mut cl = crate::client::Client::host(me, port, (pip, pport));
                    cl.rsa_public = self.rsa_public;
                    self.client = Some(cl);
                }
                let c = self.conns.get_mut(&peer).unwrap();
                c.key_in = true;
                // func_00640940: the key compared with the one held (func_0062FDD8): equal, acknowledged; greater,
                // taken, acknowledged and answered with it; smaller (or none held yet), answered with the one held.
                // The answer rewrites the key datagram still in the ring (func_00640B70), else queues a new one.
                let k = **k;
                let cur = c.keys.iter().copied().max_by(|a, b| crypt::key_order(a, b));
                let ord = match (&cur, c.own) {
                    (Some(h), true) => crypt::key_order(&k, h),
                    _ => std::cmp::Ordering::Less,
                };
                let ack = |c: &mut Conn| {
                    let mut a = vec![d.flags];
                    a.extend_from_slice(&d.seq.to_le_bytes());
                    c.ring.push(Queued { ty: 0x20, shared: 0, seq: 0, payload: a, sent: 0, last: Vec::new(), taken: 0, closed: false, holes: Vec::new() });
                };
                match ord {
                    std::cmp::Ordering::Equal => ack(c),
                    std::cmp::Ordering::Greater => {
                        c.keys.push(k);
                        ack(c);
                        Self::answer_key(c, k);
                    }
                    std::cmp::Ordering::Less => {
                        if let Some(h) = cur.filter(|_| c.own) {
                            Self::answer_key(c, h);
                        }
                    }
                }
            }
            Body::Ack { flags, seq, .. } => {
                if let Some(i) = c.ring.iter().position(|q| q.sent > 0 && (q.ty | 0x80) == *flags && q.seq == *seq) {
                    let q = c.ring.remove(i);
                    // (lane n11) the key acked: rt_p2p's connection up (func_00641308 -> state 11 -> 12, event 4)
                    if q.shared & 0x80 != 0 && self.client.is_some() {
                        made.push(Up::KeyAcked);
                    }
                }
            }
            _ => {
                if d.flags & 0x40 != 0 && d.flags & 4 != 0 {
                    let mut ack = vec![d.flags];
                    ack.extend_from_slice(&d.seq.to_le_bytes());
                    c.ring.push(Queued { ty: 0x20, shared: 0, seq: 0, payload: ack, sent: 0, last: Vec::new(), taken: 0, closed: false, holes: Vec::new() });
                }
                if let (Body::P2p(m), true) = (&d.body, self.client.is_some()) {
                    made.push(Up::P2p(m.clone()));
                }
                if let Body::Dme(recs) = &d.body {
                    for r in recs {
                        if let Record::Dme(Dme::ClientConnects(cc)) = r {
                            self.peer_client = cc.client;
                        }
                        if self.client.is_some() {
                            made.push(Up::Dme(self.peer_client, r.clone()));
                        }
                        if let Record::Dme(Dme::JoinAccept(j)) = r {
                            self.last_time = j.time as u32; // NetResetTime: the session's clock
                        }
                        if let Record::Dme(Dme::Ping(p)) = r {
                            if p.request != 0 {
                                c.pings.push_back(p.slot);
                            } else if let Some(u) = self.ping_slots.get_mut(p.slot as usize) {
                                *u = false; // func_0061E300: the answer frees its slot
                            }
                        }
                    }
                }
            }
        }
        // the records go up to DME (rt_p2p's poll, func_0063A5C0) after RT's reads and flush: what they make is
        // queued after the reads' acks have gone (see `dispatch`)
        if !made.is_empty() {
            self.pending.push((peer, made));
        }
    }

    /// (lane n11) What the records read made, queued: when RT's flush after the reads has sent everything queued
    /// before them (a send finding the ring empty), or at the update's next step (its object updates, its end). The
    /// record places DME's dispatch both ways -- inside zNetJoin's wait the JoinAccept's records go out in the same
    /// burst as the read's ack, in a frame's update a ClientUpdate read waits for the next update's send -- and this
    /// rule takes both.
    fn dispatch(&mut self) {
        for (peer, ups) in std::mem::take(&mut self.pending) {
            let Some(cl) = self.client.as_mut() else { return };
            cl.now = self.last_time;
            let mut outs = Vec::new();
            for u in ups {
                outs.extend(match u {
                    Up::KeyAcked => cl.key_acked(),
                    Up::P2p(m) => cl.p2p(&m),
                    Up::Dme(from, r) => cl.record(from, &r),
                });
            }
            self.enqueue_gen(&peer, outs);
        }
    }

    /// func_00640B70: the key written into the key datagram still in the ring (its seal undone), else a new one.
    fn answer_key(c: &mut Conn, k: RcKey) {
        if let Some(q) = c.ring.iter_mut().find(|q| q.shared & 0x80 != 0 && q.ty & 0x40 != 0 && q.payload.len() == 64) {
            q.payload = k.to_vec();
            q.last.clear(); // sealed again when next sent
            q.taken = 0;
            return;
        }
        let seq = c.seq_rel.unwrap_or(0);
        if let Some(n) = c.seq_rel.as_mut() {
            *n = n.wrapping_add(1);
        }
        c.ring.push(Queued { ty: 0x44, shared: 0x80, seq, payload: k.to_vec(), sent: 0, last: Vec::new(), taken: 0, closed: false, holes: Vec::new() });
    }

    /// The first datagram of the ring not yet sent (the held updates aside).
    fn next_unsent(c: &Conn) -> Option<usize> {
        c.ring.iter().position(|q| q.sent == 0 && q.ty != 0xFF)
    }

    /// A send of the record's datagram `l` (its line the comparison); `at`, the field it reaches the wire when the clock
    /// model placed it ([`Event::Flush`]), else the record's.
    fn send(&mut self, l: &Line, next_time: u32, at: Option<u32>) {
        if self.wire.is_none() {
            return self.send_one(l, next_time);
        }
        let taken0 = self.report.taken.clone();
        let (d0, v0) = (self.report.derived, self.report.divergences.len());
        self.last_gen = None;
        self.send_one(l, next_time);
        let (bytes, how) = if self.report.divergences.len() > v0 {
            // (lane n22) in a played round the record's bytes never go out: a send this side made nothing for is none
            match self.last_gen.take() {
                Some(g) => (g, "DIVERGED"),
                None if self.play => {
                    self.report.take("DIVERGED: nothing made (play: not sent)");
                    return;
                }
                None => (l.bytes.clone(), "DIVERGED"),
            }
        } else if self.report.derived > d0 {
            (l.bytes.clone(), "generated")
        } else {
            let why = self.report.taken.iter().find(|(k, n)| taken0.get(*k) != Some(n)).map_or("taken", |(k, _)| *k);
            match self.last_gen.take() {
                Some(g) if why == MASKED => (g, why),
                _ => (l.bytes.clone(), why),
            }
        };
        let mut line = l.clone();
        line.field = at.unwrap_or(l.field);
        self.wire.as_mut().unwrap().push(Wire { line, bytes, how });
    }

    fn send_one(&mut self, l: &Line, next_time: u32) {
        self.report.out += 1;
        let peer = l.peer().to_string();
        // a flush walks the whole ring: what is queued now goes in this run of sends
        if let Some(c) = self.conns.get_mut(&peer)
            && l.bytes.len() >= 8
            && l.bytes[4..8] != [0, 0, 0, 0]
        {
            c.last_send = Some(self.field);
            for q in c.ring.iter_mut().filter(|q| q.ty != 0xFF) {
                q.closed = true;
            }
        }
        let d = match self.rec.decode(&peer, &l.bytes) {
            Ok(d) => d,
            Err(e) => {
                self.report.divergences.push(format!("field {}: the record's datagram does not decode: {e}", l.field));
                return;
            }
        };
        let kind = kinds(&d);
        let e = self.report.by_kind.entry(kind.clone()).or_default();
        e.0 += 1;
        if d.id == 0 {
            self.report.take("unconnected (voice, lobby)");
            return;
        }
        if !self.conns.contains_key(&peer) {
            self.conns.insert(peer.clone(), Conn { id: d.id, ..Conn::default() });
        }
        if let Body::Key(k) = &d.body {
            // the key datagram in the ring (an answer, or a resend after its timer -- sealed again if rewritten)
            let sw = self.sw.clone();
            let c = self.conns.get_mut(&peer).unwrap();
            if let Some(q) = c.ring.iter_mut().find(|q| q.shared & 0x80 != 0 && q.payload.len() == 64) {
                if q.last.is_empty() {
                    let g = seal(&sw, None, q.ty, q.shared, &q.payload)
                        .map(|(f, b, t)| bytes(f, q.shared, c.id, q.seq, 64, &b, t))
                        .unwrap_or_default();
                    q.sent += 1;
                    q.last = g.clone();
                    self.last_gen = Some(g.clone());
                    if g == l.bytes {
                        if q.sent > 1 {
                            self.report.take("retransmission (RT's timer)");
                        } else {
                            self.report.derived += 1;
                            self.report.by_kind.get_mut(&kind).unwrap().1 += 1;
                        }
                    } else {
                        self.report.divergences.push(format!("field {}: the key datagram differs", l.field));
                        q.last = l.bytes.clone();
                    }
                    return;
                }
                if q.last == l.bytes {
                    q.sent += 1;
                    self.report.take("retransmission (RT's timer)");
                    return;
                }
            }
            // this end's own key, first sent: the RNG's (KM_CreateRandomRCKey), with the connection's first reliable
            // sequence (func_0063DCE8)
            if !c.keys.contains(k) {
                c.keys.push(**k);
            }
            c.own = true;
            if c.seq_rel.is_none() {
                c.seq_rel = Some(d.seq.wrapping_add(1));
            }
            // (lane n11) the end that sends a connection's first key connects: the joiner, whose DME and rt_p2p
            // records are made here from now on
            if !c.key_in && self.client.is_none() {
                let (ip, port) = l.src.split_once(':').unwrap_or((&l.src, "0"));
                let mut a = [0u8; 4];
                for (x, p) in a.iter_mut().zip(ip.split('.')) {
                    *x = p.parse().unwrap_or(0);
                }
                let mut cl = crate::client::Client::new(a, port.parse().unwrap_or(0));
                cl.rsa_public = self.rsa_public;
                self.client = Some(cl);
            }
            c.ring.retain(|q| !(q.shared & 0x80 != 0 && q.payload.len() == 64));
            c.ring.push(Queued { ty: d.flags & 0x7F, shared: d.shared, seq: d.seq, payload: k.to_vec(), sent: 1, last: l.bytes.clone(), taken: 1, closed: true, holes: Vec::new() });
            // (lane n14) made from the generator: the connecting end's draws are key, id, a word, sequence; the
            // accepting end's a word, sequence, key (its id the peer's)
            let accepts = c.key_in;
            let peer_id = c.id;
            if let Some(mt) = self.mt.as_mut() {
                let mut w = |n: usize| (0..n).map(|_| mt.draw()).collect::<Vec<u32>>();
                let (key, id, seq) = if accepts {
                    let pre = w(2);
                    (w(16), peer_id, pre[1])
                } else {
                    let key = w(16);
                    let rest = w(3);
                    (key, rest[0], rest[2])
                };
                let payload: Vec<u8> = key.iter().flat_map(|x| x.to_le_bytes()).collect();
                let g = seal(&self.sw, None, 0x44, 0x80, &payload).map(|(f, b, t)| bytes(f, 0x80, id, seq, 64, &b, t)).unwrap_or_default();
                self.last_gen = Some(g.clone());
                if g == l.bytes {
                    self.report.derived += 1;
                    self.report.by_kind.get_mut(&kind).unwrap().1 += 1;
                    *self.report.made.entry("key exchange (net::mt, the clock's seed)").or_default() += 1;
                } else {
                    self.report.divergences.push(format!("field {}: the key exchange from net::mt differs", l.field));
                }
                return;
            }
            self.report.take("key exchange (RNG)");
            return;
        }
        // the held updates up to here: the first one this send shows opens the object filter
        self.release_held(&peer, &d);
        let c = &self.conns[&peer];
        // a retransmission: a reliable datagram sent before, sent again by its timer
        if let Some(i) = c.ring.iter().position(|q| q.sent > 0 && q.last == l.bytes) {
            self.conns.get_mut(&peer).unwrap().ring[i].sent += 1;
            self.report.take("retransmission (RT's timer)");
            return;
        }
        // (lane n11) the game's calls the record's send shows (zNetJoin, zNetCreateObject, NetSetMyClientObject),
        // and DME's object pass
        if Self::next_unsent(&self.conns[&peer]).is_none() {
            self.dispatch();
        }
        self.game_calls(&peer, &d, next_time);
        let c = &self.conns[&peer];
        let mut cand = Self::next_unsent(c);
        // DME's own records (and rt_p2p's), pings: queued where the record shows them
        if let Some(fix) = self.untraced(&peer, &d, cand, next_time) {
            cand = Some(fix);
        }
        let Some(i) = cand else {
            self.report.divergences.push(format!("field {}: the record sends {kind}, the ring is empty", l.field));
            return;
        };
        let rp = Session::payload(&d).unwrap_or_default();
        let part = self.fit(&peer, i, &rp);
        let c = &self.conns[&peer];
        let q = &c.ring[i];
        let g = self.emit(&peer, q).unwrap_or_default();
        self.last_gen = Some(g.clone());
        // (lane n36) the same message but for bytes the sender never writes (`Datagram::masked`: a Hit's bitfield bits
        // 5-7, the port's stack): generated, and OUR bytes go out (`send`), not the record's
        let masked_equal = g != l.bytes && !matches!(d.body, Body::Key(_)) && self.rec.decode(&peer, &g).is_ok_and(|gd| gd.masked() == d.masked());
        if masked_equal {
            self.report.take(MASKED);
        } else if g != l.bytes {
            let rp = Session::payload(&d).unwrap_or_default();
            let what = format!(
                "field {}: generated {:02x} seq {:08x} {} payload bytes {:02x?}, the record {:02x} seq {:08x} {kind} {:02x?}",
                l.field,
                q.ty,
                q.seq,
                q.payload.len(),
                &q.payload[..q.payload.len().min(24)],
                d.flags,
                d.seq,
                &rp[..rp.len().min(24)]
            );
            self.report.divergences.push(what);
            // resynchronise: the record's datagram replaces the generated one
            let c = self.conns.get_mut(&peer).unwrap();
            let q = &mut c.ring[i];
            q.payload = Session::payload(&d).unwrap_or_default();
            q.ty = d.flags & 0x7F;
            q.seq = d.seq;
        } else if masked_equal {
        } else if q.taken != 0 {
            self.report.take("DME's or rt_p2p's own records");
        } else if let Some(why) = part {
            self.report.take(why);
        } else {
            self.report.derived += 1;
            self.report.by_kind.get_mut(&kind).unwrap().1 += 1;
        }
        let c = self.conns.get_mut(&peer).unwrap();
        let q = &mut c.ring[i];
        if q.ty & 4 != 0 {
            q.sent += 1;
            q.last = l.bytes.clone();
        } else {
            c.ring.remove(i);
        }
    }

    /// (lane n13) DME's `CurrentNetTime` as the last update left it (the `time net` its zNetUpdate ended with): the net
    /// time a game call made between two updates is stamped with (`zNetCreateObject`'s `field_24`).
    pub fn net_time(&self) -> u32 {
        self.last_time
    }

    /// (lane n11) The game's bytes of one of this client's objects now (by class and name: `PersonaObject` ...).
    pub fn set_object(&mut self, class: u8, name: &[u8], data: &[u8]) {
        for o in self.objects.iter_mut().filter(|o| o.0 == class && o.1 == name && o.2.len() == data.len()) {
            o.2 = data.to_vec();
        }
        if let Some(cl) = self.client.as_mut()
            && let Some(i) = cl.object(class, name).map(|o| o.index)
        {
            cl.set_data(i, data);
        }
    }

    /// (lane n29) `zNetCreateObject` with no connection up: the object is this side's (its field pass the caller's bytes,
    /// the record's `field out` lines the comparison), taken whole by the next update's object pass with no one to
    /// send to. Answers its index (`None`: no DME client here).
    pub fn create_unconnected(&mut self, class: u8, name: &[u8], data: Vec<u8>) -> Option<u16> {
        let cl = self.client.as_mut()?;
        let i = cl.create(class, name, data, self.last_time as i32, false);
        if !self.own_extra.contains(&class) {
            self.own_extra.push(class);
        }
        self.unconnected.push(i);
        *self.report.instants.entry("zNetCreateObject (no connection)").or_default() += 1;
        Some(i)
    }

    /// (lane n35) Objects of `class` this side's from here on, besides [`Sender::own_only`]'s (the session master's game
    /// object once its play writes it: UpdateLocalGame).
    pub fn own_also(&mut self, class: u8) {
        if !self.own_extra.contains(&class) {
            self.own_extra.push(class);
            // the host's game object was the record's (taken) through the front end: this side's from here
            if let Some(cl) = self.client.as_mut() {
                cl.untake(class);
            }
        }
    }

    /// (lane n35) One field of this side's object of `class` as it stands (the game's last write).
    pub fn own_field(&self, class: u8, id: u8) -> Option<Vec<u8>> {
        let o = self.client.as_ref()?.objects.iter().find(|o| o.class == class && !o.taken)?;
        Some(o.data[o.ranges().get(id as usize)?.clone()].to_vec())
    }

    /// (lane n21) The game's write of one field of this side's object(s) of `class` (UpdateLocalSeal's).
    pub fn set_field(&mut self, class: u8, id: u8, bytes: &[u8]) {
        if let Some(cl) = self.client.as_mut() {
            let idx: Vec<u16> = cl.objects.iter().filter(|o| o.class == class && !o.taken).map(|o| o.index).collect();
            for i in idx {
                cl.set_field(i, id, bytes);
            }
        }
    }

    /// (lane n11) DME's field pass over this client's objects the caller keeps, once an update (`func_0061BA10`'s
    /// walk in index order, `func_0061A6D8` each), at `CurrentNetTime` `now`.
    fn own_pass(&mut self, now: u32, below: u16) {
        if !self.own_fields {
            return;
        }
        let Some(cl) = self.client.as_mut() else { return };
        if !cl.joined {
            return;
        }
        // (lane n14) DME's pass goes by object index (`func_0061A488`): at an update the record shows for object k our
        // objects through k are passed (k's own, if ours), the rest later -- the host's persona (1) after its game
        // object's (0, the record's) major-state update, as the record sends them
        // (lane n29) `func_0061BA10`'s object pass first: an object never sent whole is taken whole now -- with no
        // connection up, to no one (its fields stamped, its bytes kept: the field pass compares from here)
        for i in std::mem::take(&mut self.unconnected) {
            if cl.take_whole(i, now) {
                *self.report.made.entry("FullUpdate (no connection: to no one)").or_default() += 1;
            } else {
                self.unconnected.push(i);
            }
        }
        let only = self.own_only;
        let extra = &self.own_extra;
        let idx: Vec<u16> = cl.objects.iter().filter(|o| !o.taken && o.index < below && !self.own_passed.contains(&o.index) && (only.is_none_or(|k| k == o.class) || extra.contains(&o.class))).map(|o| o.index).collect();
        self.own_passed.extend(&idx);
        let mut recs = vec![];
        for i in idx {
            if let Some((class, n, pairs)) = cl.field_pass(i, now) {
                recs.push((i, class, n, pairs));
            }
        }
        let peers: Vec<String> = self.conns.keys().cloned().collect();
        for (index, class, n, pairs) in recs {
            let mut rec = vec![0, 3, class, n];
            rec.extend_from_slice(&index.to_le_bytes());
            rec.extend_from_slice(&pairs);
            let mc = update_class(class, &pairs).unwrap_or(0);
            for p in &peers {
                self.enqueue(p, rt_type(mc), rec.clone(), 0);
            }
            *self.report.made.entry("FieldUpdate (own object)").or_default() += 1;
            self.own_made.push((index, class, n, pairs));
        }
    }

    /// (lane n11) The update's end: the field updates made against the record's lines for them.
    fn own_check(&mut self, field: u32) {
        self.own_passed.clear();
        let (made, want) = (std::mem::take(&mut self.own_made), std::mem::take(&mut self.own_want));
        self.report.own_fields.0 += made.len();
        self.report.own_fields.1 += want.len();
        if made == want {
            self.report.own_fields.2 += made.len();
        } else {
            self.report.divergences.push(format!("field {field}: own objects' field updates made {made:02x?}, the record's {want:02x?}"));
        }
    }

    /// (lane n11) The candidate against the record's payload `rp`: a datagram the record shows ending at one of its
    /// records is cut there (RT's flush instant, the record's: the rest a datagram of its own, a reliable one taking
    /// the next sequence), then its holes filled from the record's bytes. Answers the first part taken, if any.
    fn fit(&mut self, peer: &str, i: usize, rp: &[u8]) -> Option<&'static str> {
        let c = self.conns.get_mut(peer)?;
        // a datagram the record shows longer: the flush did not run between (RT's clock, the record's) -- the next
        // queued datagrams of its type join it, a reliable one giving its sequence back
        while c.ring[i].payload.len() < rp.len() && c.ring[i].ty & 0x20 == 0 {
            let Some(j) = (i + 1..c.ring.len()).find(|&j| c.ring[j].sent == 0 && c.ring[j].ty != 0xFF && c.ring[j].ty & 0x20 == 0) else { break };
            let (a, b) = (&c.ring[i], &c.ring[j]);
            if b.ty & 7 != a.ty & 7 || a.payload.len() + b.payload.len() > MAX_PACKET || b.taken != 0 {
                break;
            }
            let b = c.ring.remove(j);
            let at = c.ring[i].payload.len();
            c.ring[i].holes.extend(b.holes.into_iter().map(|(r, w)| (r.start + at..r.end + at, w)));
            c.ring[i].payload.extend_from_slice(&b.payload);
            if b.ty & 4 != 0 {
                for r in c.ring.iter_mut().filter(|r| r.sent == 0 && r.ty & 4 != 0 && r.ty != 0xFF && r.seq.wrapping_sub(b.seq) as i32 > 0) {
                    r.seq = r.seq.wrapping_sub(1);
                }
                if let Some(s) = c.seq_rel.as_mut() {
                    *s = s.wrapping_sub(1);
                }
            }
        }
        let q = &c.ring[i];
        if q.holes.is_empty() && q.payload.len() <= rp.len() {
            return None;
        }
        if q.payload.len() > rp.len() && q.ty & 0x20 == 0 {
            // a DME payload cut at a record boundary
            let n = dme::parse(rp).map(|r| r.len()).unwrap_or(0);
            let mine = dme::parse(&q.payload).unwrap_or_default();
            if n > 0 && n < mine.len() {
                let mut head = Vec::new();
                dme::write(&mine[..n], &mut head).ok()?;
                if head.len() == rp.len() {
                    let cut = head.len();
                    let q = &mut c.ring[i];
                    let rest = q.payload.split_off(cut);
                    let (h0, h1): (Vec<_>, Vec<_>) = q.holes.drain(..).partition(|(r, _)| r.end <= cut);
                    q.holes = h0;
                    let h1 = h1.into_iter().map(|(r, w)| (r.start - cut..r.end - cut, w)).collect();
                    let (ty, seq) = (q.ty, q.seq);
                    let mut nseq = 0;
                    if ty & 4 != 0 {
                        nseq = seq.wrapping_add(1);
                        for r in c.ring.iter_mut().filter(|r| r.sent == 0 && r.ty & 4 != 0 && r.ty != 0xFF && r.seq != seq) {
                            r.seq = r.seq.wrapping_add(1);
                        }
                        if let Some(s) = c.seq_rel.as_mut() {
                            *s = s.wrapping_add(1);
                        }
                    }
                    c.ring.insert(i + 1, Queued { ty, shared: 0, seq: nseq, payload: rest, sent: 0, last: Vec::new(), taken: 0, closed: false, holes: h1 });
                }
            }
        }
        let q = &mut c.ring[i];
        if q.payload.len() != rp.len() {
            return None;
        }
        let mut part = None;
        for (r, why) in &q.holes {
            q.payload[r.clone()].copy_from_slice(&rp[r.clone()]);
            if *why == crate::client::OPAQUE {
                self.report.opaque_carried += r.len();
            } else {
                part.get_or_insert(*why);
            }
        }
        part
    }

    /// (lane n11) What the record's send shows of the game's calls on a joiner -- no game-level line marks them, so
    /// their instants are the record's: `zNetJoin` (its announcement, while this client is in state 2), an object
    /// this client made (`zNetCreateObject`: its bytes the caller's [`Sender::objects`], else the record's),
    /// `NetSetMyClientObject` (a ClientUpdate naming a made object); then DME's object pass (`func_0061BA10`) when the
    /// datagram carries this client's full updates.
    fn game_calls(&mut self, peer: &str, d: &rt::Datagram, now: u32) {
        if self.client.is_none() {
            return;
        }
        let Body::Dme(recs) = &d.body else { return };
        // the record's next datagrams: an object made at the same net time as one shown here was made by the same
        // game call (CreateLocalPersona makes the persona and the blather)
        let mut later: Vec<FullUpdate> = Vec::new();
        if recs.iter().any(|r| matches!(r, Record::Dme(Dme::FullUpdate(_)))) {
            let mut s = self.rec.clone();
            for l in &self.ahead {
                if l.peer() != peer {
                    continue;
                }
                if let Ok(x) = s.decode(peer, &l.bytes)
                    && let Body::Dme(rs) = &x.body
                {
                    later.extend(rs.iter().filter_map(|r| if let Record::Dme(Dme::FullUpdate(u)) = r { Some(u.clone()) } else { None }));
                }
            }
        }
        let cl = self.client.as_mut().unwrap();
        let me = cl.me;
        let mut made = Vec::new();
        let mut full = false;
        for r in recs {
            match r {
                Record::Dme(Dme::StateReply(_)) if cl.state == 2 => {
                    // zNetJoin's parameters: m_NetObjectCount 100, m_DataStreamCount 0 (znet.h:124-125)
                    made.extend(cl.net_join(100, 0));
                    *self.report.instants.entry("zNetJoin").or_default() += 1;
                }
                Record::Dme(Dme::FullUpdate(u)) if Some(u.head.creator) == me => {
                    full = true;
                    // (lane n12) the objects one game call made, in the order DME gave them their indices (the
                    // session master's game object, persona and blather come in two datagrams)
                    let here = recs.iter().filter_map(|r| if let Record::Dme(Dme::FullUpdate(x)) = r { Some(x) } else { None });
                    let mut group: Vec<&FullUpdate> =
                        here.chain(later.iter()).filter(|x| x.head.creator == u.head.creator && x.head.x0c == u.head.x0c).collect();
                    group.sort_by_key(|x| x.head.index);
                    group.dedup_by_key(|x| x.head.index);
                    for u in group {
                        if cl.objects.iter().any(|o| o.index == u.head.index) {
                            continue;
                        }
                        let name: Vec<u8> = u.head.name.0.iter().copied().take_while(|&b| b != 0).collect();
                        // the call's net time: the caller's with its bytes, else the record's (its instant the record's)
                        let (data, taken, at) = match self.objects.iter().position(|o| o.0 == u.head.class && o.1 == name) {
                            Some(k) => {
                                let o = self.objects.remove(k);
                                (o.2, false, o.3.unwrap_or(self.last_time as i32))
                            }
                            // (lane n21) the play's own SEAL: the record's first bytes, this side's from then on
                            None if self.own_class == Some(u.head.class) => (u.data.clone(), false, u.head.x0c),
                            None => (u.data.clone(), true, u.head.x0c),
                        };
                        // (lane n12) the call's arguments as the head shows them (zNetCreateObject's ownership and
                        // lifespan: field_03, the status, the owner -- a turret's 0, 3, -1)
                        let i = cl.create(u.head.class, &name, data, at, taken);
                        cl.set_head(i, u.head.x03, u.head.status, u.head.owner);
                        *self.report.instants.entry("zNetCreateObject").or_default() += 1;
                    }
                }
                // (lane n13) the game's NetFreeObject on an object of ours (a grenade gone off: UpdateLocalGrenade at
                // m_grenadestate 3) -- its instant the record's (the game's call; no game-level line marks it)
                Record::Dme(Dme::ObjectFree(i)) if cl.objects.iter().any(|o| o.index == *i) => {
                    made.extend(cl.free(*i));
                    *self.report.instants.entry("NetFreeObject").or_default() += 1;
                }
                _ => {}
            }
        }
        for r in recs {
            if let Record::Dme(Dme::ClientUpdate(u)) = r
                && Some(u.client) == me
                && u.w[0] < 4096
                && u.w[0] != 0
                && cl.objects.iter().any(|o| o.index == u.w[0])
                && !made.iter().any(|o: &crate::client::Out| o.what == "ClientUpdate")
                && cl.my_object() != u.w[0]
            {
                made.extend(cl.set_my_object(u.w[0]));
                *self.report.instants.entry("NetSetMyClientObject").or_default() += 1;
            }
        }
        let pass = if full && cl.pass_due() { cl.object_pass(now) } else { Vec::new() };
        // the game's calls came before this update's reads: queued ahead of the acks those reads queued -- and
        // (lane n18) so did the object pass that follows them (the update's after tNow: the host's 7798 queues the
        // ClientUpdates, the game object and persona, then the blather in a datagram of its own -- 307 + 498 bytes
        // are past `nMaxPacket` -- and 7800's reads queue their ack behind both). With 1438 the blather joined the
        // calls' datagram and the order never showed.
        let c = self.conns.get_mut(peer).unwrap();
        let k = c.ring.iter().rposition(|q| !(q.ty == 0x20 && q.sent == 0)).map_or(0, |k| k + 1);
        let acks = c.ring.split_off(k);
        self.enqueue_gen(peer, made);
        self.enqueue_gen(peer, pass);
        self.conns.get_mut(peer).unwrap().ring.extend(acks);
    }

    /// Held updates (made before the peer's first): those before the first this datagram carries are dropped (the
    /// filter held them back), that one and the rest go to the ring as made.
    fn release_held(&mut self, peer: &str, d: &rt::Datagram) {
        let c = self.conns.get_mut(peer).unwrap();
        if c.objects || !c.ring.iter().any(|q| q.ty == 0xFF) {
            return;
        }
        let shown: Vec<Vec<u8>> = match &d.body {
            Body::Dme(recs) | Body::Ack { appended: recs, .. } => recs
                .iter()
                .filter(|r| matches!(r, Record::Dme(Dme::FieldUpdate(_))))
                .map(|r| {
                    let mut b = Vec::new();
                    dme::write(std::slice::from_ref(r), &mut b).unwrap();
                    b
                })
                .collect(),
            _ => Vec::new(),
        };
        let Some(first) = shown.first() else { return };
        if !c.ring.iter().any(|q| q.ty == 0xFF && &q.payload == first) {
            return;
        }
        c.objects = true;
        // the ring made again in its order: the held updates before the first shown dropped, the rest queued where
        // they were made (func_0063E928 against what was queued before them; a reliable one takes the sequence the
        // first reliable datagram queued after it held, and those after it one more)
        let old = std::mem::take(&mut c.ring);
        let mut dropping = true;
        for q in old {
            if q.ty != 0xFF {
                c.ring.push(q);
                continue;
            }
            if dropping && &q.payload != first {
                self.report.updates_unsent += 1;
                continue;
            }
            dropping = false;
            let ty = rt_type(q.shared);
            if ty & 1 == 0 {
                let mut found: Option<usize> = None;
                for (i, r) in c.ring.iter().enumerate() {
                    if r.sent != 0 || r.closed || r.ty == 0xFF {
                        continue;
                    }
                    if found.is_some() && ty & 2 != 0 && r.ty & 2 != 0 {
                        found = None;
                    }
                    if r.ty & 7 == ty & 7 && found.is_none() && r.payload.len() + q.payload.len() <= MAX_PACKET {
                        found = Some(i);
                    }
                }
                if let Some(i) = found {
                    c.ring[i].payload.extend_from_slice(&q.payload);
                    continue;
                }
            }
            let seq = if ty & 4 != 0 {
                let s = c.seq_rel.unwrap_or(0);
                if let Some(n) = c.seq_rel.as_mut() {
                    *n = n.wrapping_add(1);
                }
                s
            } else {
                0
            };
            c.ring.push(Queued { ty: ty | 0x40, shared: 0, seq, payload: q.payload, sent: 0, last: Vec::new(), taken: 0, closed: false, holes: Vec::new() });
        }
    }

    /// A datagram the record sends whose records the game's lines do not make: DME's own (taken, queued where it
    /// went: before the candidate, taking its reliable sequence) or a ping (made: the time and slot by
    /// `func_0061BEE8`/`func_0061E300`). Answers the ring index to send.
    fn untraced(&mut self, peer: &str, d: &rt::Datagram, cand: Option<usize>, next_time: u32) -> Option<usize> {
        let made = self.client.is_some();
        let host = self.client.as_ref().is_some_and(|c| c.is_host());
        let untraced = |r: &Record| untraced(r) && !(made && made_here(r, host));
        let recs: Vec<Record> = match &d.body {
            Body::Dme(r) => r.clone(),
            Body::P2p(p2p::Msg::Tag { .. } | p2p::Msg::Ready) if made => return None,
            Body::P2p(p2p::Msg::Info(_)) if host => return None,
            Body::P2p(m) => {
                // rt_p2p's own message: taken whole
                let mut p = Vec::new();
                m.write(&mut p);
                return Some(self.insert_taken(peer, d, p, cand, 1));
            }
            _ => return None,
        };
        let c = &self.conns[peer];
        // a candidate whose records the datagram starts with, the rest DME's own: appended to it
        if let Some(i) = cand {
            let mine = dme::parse(&c.ring[i].payload).unwrap_or_default();
            let ty = c.ring[i].ty;
            if c.ring[i].payload.len() < Session::payload(d).map(|p| p.len()).unwrap_or(0)
                && recs.len() > mine.len()
                && recs[..mine.len()] == mine[..]
                && recs[mine.len()..].iter().all(&untraced)
                && ty & 0x7 == d.flags & 0x7
            {
                let mut extra = Vec::new();
                dme::write(&recs[mine.len()..], &mut extra).ok()?;
                let n = recs.len() - mine.len();
                let q = &mut self.conns.get_mut(peer).unwrap().ring[i];
                q.payload.extend_from_slice(&extra);
                q.taken += n;
                return Some(i);
            }
        }
        if recs.len() == 1
            && let Record::Dme(Dme::Ping(p)) = &recs[0]
        {
            let c = self.conns.get_mut(peer).unwrap();
            let (time, slot) = if p.request != 0 {
                // func_0061BEE8's round (more than 3 s past the last: after the clock moved, this update's time) or
                // func_006192A0 from the receive's handling (the clock not yet moved: the last update's)
                let t = if self.ping_round.wrapping_add(3000) < next_time {
                    self.ping_round = next_time;
                    next_time
                } else {
                    self.last_time
                };
                let s = self.ping_slots.iter().position(|u| !u).unwrap_or(32);
                if let Some(u) = self.ping_slots.get_mut(s) {
                    *u = true;
                }
                (t as i32, s as u8)
            } else {
                (self.last_time as i32, c.pings.pop_front().unwrap_or(0xFF))
            };
            let mut pay = vec![0, 1];
            pay.extend_from_slice(&time.to_le_bytes());
            pay.push(slot);
            pay.push(p.request as u8);
            pay.extend_from_slice(&p.pad6.0); // never written (the struct's tail): opaque
            let at = cand.unwrap_or(c.ring.len());
            c.ring.insert(at, Queued { ty: 0x41, shared: 0, seq: 0, payload: pay, sent: 0, last: Vec::new(), taken: 0, closed: false, holes: Vec::new() });
            return Some(at);
        }
        if !recs.is_empty() && recs.iter().all(&untraced) {
            let p = Session::payload(d).ok()?;
            let n = recs.len();
            return Some(self.insert_taken(peer, d, p, cand, n));
        }
        None
    }

    /// DME's or rt_p2p's datagram queued before the candidate: a reliable one takes the sequence the candidate held,
    /// every reliable datagram queued after it one more.
    fn insert_taken(&mut self, peer: &str, d: &rt::Datagram, payload: Vec<u8>, cand: Option<usize>, n: usize) -> usize {
        let c = self.conns.get_mut(peer).unwrap();
        let ty = d.flags & 0x7F;
        let at = cand.unwrap_or(c.ring.len());
        let mut seq = 0;
        if ty & 4 != 0 {
            let first = c.ring[at..].iter().filter(|q| q.sent == 0 && q.ty & 4 != 0 && q.ty != 0xFF).map(|q| q.seq).next();
            seq = first.or(c.seq_rel).unwrap_or(d.seq);
            for q in c.ring[at..].iter_mut().filter(|q| q.sent == 0 && q.ty & 4 != 0 && q.ty != 0xFF) {
                q.seq = q.seq.wrapping_add(1);
            }
            if let Some(s) = c.seq_rel.as_mut() {
                *s = s.wrapping_add(1);
            } else {
                // the connection's first reliable sequence: the RNG's
                c.seq_rel = Some(d.seq.wrapping_add(1));
                seq = d.seq;
            }
        }
        c.ring.insert(at, Queued { ty, shared: d.shared, seq, payload, sent: 0, last: Vec::new(), taken: n, closed: false, holes: Vec::new() });
        at
    }
}

/// The schedule check over a record's `field out` lines: each field sent after more than its rate of net time since it
/// was last sent (the update's net time is the `time net` line its `zNetUpdate` ends with).
pub fn schedule_check(events: &[(Event, Option<u32>)], report: &mut Report) {
    let mut last: BTreeMap<(u16, u8, u8), u32> = BTreeMap::new();
    for (e, t) in events {
        let Event::FieldOut { field, index, class, pairs, .. } = e else { continue };
        let Some(t) = t else { continue };
        let Some(fs) = update_fields(*class, pairs) else { continue };
        for (id, _) in fs {
            report.fields_sent += 1;
            let rate = SCHEDULES[*class as usize][id as usize].rate;
            if let Some(&prev) = last.get(&(*index, *class, id)) {
                let gap = t.wrapping_sub(prev);
                let g = report.least_gap.entry(rate).or_insert(u32::MAX);
                *g = (*g).min(gap);
                if gap <= rate {
                    report.schedule_early.push(format!("field {field}: class {class} object {index} field {id} after {gap} ms (rate {rate})"));
                }
            }
            last.insert((*index, *class, id), *t);
        }
    }
}

/// One instance's record (its `[net]` lines) run through the generator.
pub fn run(text: &str, sw: KeyPair) -> Report {
    let events: Vec<Event> = text.lines().filter_map(record::event).collect();
    let timed = timed(&events);
    let mut outs: VecDeque<Line> = VecDeque::new();
    let mut ins: VecDeque<Line> = VecDeque::new();
    for e in &events {
        if let Event::Datagram(l) = e {
            match l.dir {
                Dir::Out => outs.push_back(l.clone()),
                Dir::In => ins.push_back(l.clone()),
            }
        }
    }
    let mut s = Sender::new(sw);
    for (e, t) in &timed {
        s.event(e, &mut outs, &mut ins, *t);
    }
    let mut r = std::mem::take(&mut s.report);
    schedule_check(&timed, &mut r);
    r
}

/// Each event with the `time net` its zNetUpdate ends with (the next one at or after it, in the same field).
pub fn timed(events: &[Event]) -> Vec<(Event, Option<u32>)> {
    let mut timed = Vec::with_capacity(events.len());
    let mut next = (0u32, u32::MAX);
    for e in events.iter().rev() {
        if let Event::TimeNet { time, field } = e {
            next = (*time, *field);
        }
        // a zNetUpdate's own time only while its `time net` line is in the same field (DME's blocking connect runs
        // NetUpdate in a loop, spinning fields, and prints none)
        timed.push((e.clone(), if next.1 == e.field() { Some(next.0) } else { None }));
    }
    timed.reverse();
    timed
}
