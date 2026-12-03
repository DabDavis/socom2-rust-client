//! (lane n11) DME's and rt_p2p's own records on a JOINER, made from their state machines rather than taken from the
//! record (docs/lan-lane-scope.md N3 item 6). (lane n12) And on the SESSION MASTER ([`Client::host`]): rt_p2p's Info
//! and tag when its key is acked (`func_0063ACA0`'s state-7 arm), a peer's ready -> DME's connect (`func_0061D7A8`
//! event 0 -> `func_00614B18`), a StateReply -> ClientState, JoinAccept and the delay value (`func_0061F410` ->
//! `func_0061FE18`), a peer's nonzero tag -> ClientUpdate (`func_0061D9B8`). The sender ([`crate::send::Sender`]) feeds this module what came in and
//! what the game asked for; it answers the records to queue, in the order the libraries queue them, each with its RT
//! type (`func_0061D478` of the message class: DME's are all class 80 -> 6, rt_p2p's `func_0063C078` type 7) and the
//! byte ranges the sender never writes.
//!
//! From the decomp (`src/lib/medius`):
//! - **rt_p2p** (rt_p2p.c): the joiner's table starts in state 0 (`func_0063A250`). When the peer acks its key
//!   datagram (`func_00641308`: the connection to state 11, the tick `func_0063F4C8` to 12 and event 4,
//!   `func_0063ACA0`'s state-1 arm) it sends `{magic, nTag}` (`func_0063C138`, nTag 0 from the zeroed allocation).
//!   An Info naming it joined (`bJoined`: `KM_SetLocalClientID(-1, nIndex)`, its entry to state 5) and the master's Tag
//!   then make `func_0063BED0` send the 4-byte magic, "ready". `func_006189C8(.., 1)` -- JoinAccept's last step --
//!   is `func_0063A760(p2p, 1)`: nTag 1 sent to every peer. A tag's bytes 5-7 are never written.
//! - **DME** (dmelocal.c, dmemessage.c, clients.c, streammedia.c): the peer layer's join (`func_00617060`) makes this
//!   client's record (state 2, `field_18`/`field_1C` 0, connected) with the index rt_p2p's Info gave. A client's
//!   ClientConnects in (`ClientConnectsPacketHandler` -> `func_00614B18`) for one not yet connected sends the voice
//!   stream's announcement (`func_00644698` -> `func_00644BD0`: world, the session's `nMaxMembers` -- set to this
//!   client's own index by `func_00643EF0` --, the voice peer's `anInfo[1,3,0,2,4]`), this client's ClientConnects
//!   (`nWorld`, its index, its address's four bytes -- bytes 6-7 never written --, `func_0062F818(0)`: the game's RSA
//!   public key, `KM_GenerateRSAKeyPair` at boot: the RNG's) and its ClientState to that client (`func_00613FD0`:
//!   state, index, `field_18`, `field_1C`, the live objects of status 3-4 it made, `nValue`, the world's `field_448`;
//!   bytes 6-7 never written); for one connected, only the ClientState. `zNetJoin` (`func_00618B38`): state 3,
//!   `field_18` = the objects asked (`m_NetObjectCount` 100), `field_1C` the streams (0), and `{3, me, 100, 0}` to each
//!   connected client. A ClientState in (`func_0061F518`) is stored; the first report of a client, while this one is
//!   in state 3, is answered with the same `{3, me, ..}`. A 0x14 message in (`func_0061F410`) is answered with a
//!   ClientState. JoinAccept (`func_0061E128`): state 4, ClientState to all, the object and stream blocks, ClientUpdate
//!   to all (`func_00612AB0`: `nMyObject`, `nFirstObject`, `nObjects`, `nFirstStream`, `nStreams`, the join name --
//!   bytes 1-7, 0x12-0x15 and the name's tail never written), `MyClientJoins` (`nMyObject` = 4096, ClientUpdate again),
//!   the joined flag, the tag. The delay message in (`func_0061F7B0`, column 23) sets `nValue` and sends ClientState
//!   to all. A client's ClientUpdate in (`ClientUpdatePacketHandler`, our state 4/5) joins it if its record has not
//!   (`NetClientJoins`: `field_29` set, a ClientUpdate to it). Each `NetUpdate` with the joined flag
//!   (`func_0061BA10`) sends every live object this client made and never sent whole (`func_0061A800(-1, ..)`), else
//!   to each client with `field_29` (then cleared): the head (creator, class, filter, `field_03`, status, owner,
//!   index, the create's net time, the period, the name -- byte 5, bytes 10-11 and the name's tail never written),
//!   every field's bytes. `NetSetMyClientObject` (`func_00612D80`) sets `nMyObject` and sends the ClientUpdate.
//!
//! Not this module's (the caller's, and why): the game's calls -- `zNetJoin`'s instant, an object's creation (its
//! class, name and bytes: the game's), `NetSetMyClientObject` -- and the voice library's `anInfo` (only its cast to
//! `STREAM_PEER {nAddr, nAddr2, nPort, nPort2, nGrid}` is in the source: the records show this console's own address
//! and port as nAddr2/nPort2, the rest 0), the RSA public key (the RNG's).

use crate::dme::{self, ClientConnects, ClientState, ClientUpdate, Dme, FullHead, FullUpdate, JoinAccept, Record, StateReply, StreamAnnounce};
use crate::p2p;
use crate::wire::{Pad, Str};
use std::collections::BTreeMap;
use std::ops::Range;

/// Why a byte range of a generated record is not this module's: `OPAQUE` bytes the sender never writes (carried, never
/// compared), or a part taken (the RNG's key, the game's object bytes).
pub const OPAQUE: &str = "opaque";
pub const RSA_KEY: &str = "the RSA public key (RNG)";
pub const GAME_DATA: &str = "an object's bytes (the game's)";
/// (lane n12) The voice library's `anInfo` word a session master announces (`func_0062BEC0`, not in the source).
pub const VOICE_INFO: &str = "the voice library's info (not in the source)";

/// One payload to queue: RT's type, the bytes, and the ranges not this module's.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub ty: u8,
    pub payload: Vec<u8>,
    pub holes: Vec<(Range<usize>, &'static str)>,
    /// What it carries, for the report.
    pub what: &'static str,
}

fn dme_out(r: Dme, holes: Vec<(Range<usize>, &'static str)>, what: &'static str) -> Out {
    let mut payload = Vec::new();
    dme::write(&[Record::Dme(r)], &mut payload).expect("a DME record");
    // the record's own offsets past DME's two-byte prefix
    let holes = holes.into_iter().map(|(r, why)| (r.start + 2..r.end + 2, why)).collect();
    Out { ty: 6, payload, holes, what }
}

fn p2p_out(m: p2p::Msg, holes: Vec<(Range<usize>, &'static str)>, what: &'static str) -> Out {
    let mut payload = Vec::new();
    m.write(&mut payload);
    Out { ty: 7, payload, holes, what }
}

/// Another client's record as this console's DME holds it.
#[derive(Clone, Debug, Default)]
struct Remote {
    connected: bool,
    /// `field_2A`: its first report seen.
    reported: bool,
    /// `field_00`: joined (NetClientJoins ran).
    joined: bool,
    /// `field_29`: owed every object whole at the next NetUpdate.
    owed: bool,
    state: u8,
    /// `nValue` (a ClientState's, kept when nonzero; the master's JoinAccept sets it to the delay value).
    value: i32,
}

/// An object this console made (`func_006199D0`).
#[derive(Clone, Debug)]
pub struct Object {
    pub index: u16,
    pub class: u8,
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    /// `field_24`: the net time at the create.
    pub created: i32,
    /// The bytes are the caller's guess to be checked ([`GAME_DATA`] when taken from the record).
    pub taken: bool,
    /// `field_2C`: sent whole once.
    sent: bool,
    /// `pOld` (the bytes as last sent, field by field) and `pnSent` (each field's net time when last sent).
    old: Vec<u8>,
    stamped: Vec<u32>,
    /// (lane n12) `zNetCreateObject`'s arguments as the head carries them: `field_03`, the status, the owner (`None`:
    /// this client's).
    head: Option<(u8, u8, i16)>,
}

impl Object {
    /// Each registered field's range in `data` (the wire's order: the fields' bytes one after another).
    pub(crate) fn ranges(&self) -> Vec<Range<usize>> {
        let mut o = 0;
        crate::schema::class(self.class).map_or(vec![], |c| {
            c.fields
                .iter()
                .map(|f| {
                    o += f.bytes();
                    o - f.bytes()..o
                })
                .collect()
        })
    }
}

/// The joiner's DME client and rt_p2p table.
#[derive(Clone, Debug, Default)]
pub struct Client {
    /// This console's address and port (the voice peer's, the ClientConnects').
    pub ip: [u8; 4],
    pub port: u16,
    /// (lane n17) The boot's RSA public key (`KM_GenerateRSAKeyPair`: [`crate::lint::key_pair`] over the boot's
    /// draws), when the caller made it: the ClientConnects' key is then made, not the record's.
    pub rsa_public: Option<[u8; 64]>,
    /// rt_p2p: the index the master's Info gave (`KM_SetLocalClientID`), the ready sent, the tag.
    pub me: Option<u8>,
    ready: bool,
    tag_sent: bool,
    /// DME's own record: state, `field_18`, `field_1C`, `nValue`, the world's `field_448`.
    pub state: u8,
    f18: u8,
    f1c: u8,
    value: i32,
    world_value: i32,
    /// `nMyObject`, `nFirstObject`, `nObjects`, `nFirstStream`, `nStreams`; the joined flag (`data_0065117C`).
    my_object: u16,
    first_object: u16,
    n_objects: u16,
    first_stream: u16,
    n_streams: u16,
    pub joined: bool,
    remotes: BTreeMap<u8, Remote>,
    pub objects: Vec<Object>,
    /// The master (`func_0061C998`).
    master: Option<u8>,
    /// (lane n12) rt_p2p's table is the session master's (state 7: `func_0063ACA0`'s first arm), its `nTag`, the
    /// peer's address and port as RT holds them, and its index in the table.
    p2p_master: bool,
    tag: u8,
    peer: Option<(String, u16)>,
    peer_index: u8,
    /// (lane n12) `CurrentNetTime` as the update that dispatches what was read found it (the receive runs before the
    /// clock is advanced): the caller's ([`crate::send::Sender`]).
    pub now: u32,
}

impl Client {
    pub fn new(ip: [u8; 4], port: u16) -> Self {
        Client { ip, port, ..Default::default() }
    }

    /// (lane n12) The SESSION MASTER's DME client and rt_p2p table: the end that receives a connection's first key.
    /// By then the hosting game has run `zNetJoin` alone in its world (`func_00618B38`'s arm with no client connected
    /// and `field_440` 0: `nValue` 1, state 5, its own master, both blocks from 0, the joined flag, `MyClientJoins`
    /// -- `nMyObject` 4096 --, then `func_006189C8(world, 1)`: rt_p2p's `nTag` 1); its index is 0 (the world's
    /// creator); `m_NetObjectCount` 100, `m_DataStreamCount` 0 (znet.h:124-125). Its table is in state 7, the
    /// connecting peer the first free entry after its own (index 1), at the address RT holds for it (`peer`).
    pub fn host(ip: [u8; 4], port: u16, peer: (String, u16)) -> Self {
        Client {
            ip,
            port,
            me: Some(0),
            state: 5,
            f18: 100,
            f1c: 0,
            value: 1,
            my_object: 4096,
            first_object: 0,
            n_objects: 100,
            first_stream: 0,
            n_streams: 0,
            joined: true,
            master: Some(0),
            p2p_master: true,
            tag: 1,
            peer: Some(peer),
            peer_index: 1,
            ..Default::default()
        }
    }

    /// Whether this is the session master's side ([`Client::host`]).
    pub fn is_host(&self) -> bool {
        self.p2p_master
    }

    /// `func_00614B18` for a client not yet connected (a ClientConnects in, or on the master rt_p2p's join of a
    /// peer): the voice stream's announcement, this client's ClientConnects; then, connected or not, its ClientState.
    fn connects(&mut self, client: u8) -> Vec<Out> {
        let me = self.me.unwrap_or(0);
        let mut out = vec![];
        let rm = self.remotes.entry(client).or_default();
        if !rm.connected {
            rm.connected = true;
            // the session master's voice info carries a word the joiner's does not (anInfo[4]: 10 on the records),
            // the voice library's: taken
            let holes = if self.p2p_master { vec![(24..28, VOICE_INFO)] } else { vec![] };
            out.push(dme_out(
                Dme::StreamAnnounce(StreamAnnounce {
                    world: 0,
                    max_members: me as i32,
                    info1: i32::from_le_bytes([self.ip[3], self.ip[2], self.ip[1], self.ip[0]]),
                    info3: self.port as i32,
                    info0: 0,
                    info2: 0,
                    info4: 0,
                }),
                holes,
                "StreamAnnounce",
            ));
            out.push(dme_out(
                Dme::ClientConnects(Box::new(ClientConnects { same_world: 0, client: me, ip: self.ip, pad6: Pad([0; 2]), key: self.rsa_public.unwrap_or([0; 64]) })),
                if self.rsa_public.is_some() { vec![(6..8, OPAQUE)] } else { vec![(6..8, OPAQUE), (8..72, RSA_KEY)] },
                "ClientConnects",
            ));
        }
        out.push(self.client_state());
        out
    }

    fn client_state(&self) -> Out {
        let me = self.me.unwrap_or(0);
        dme_out(
            Dme::ClientState(ClientState {
                state: self.state,
                client: me,
                value1: self.f18,
                value2: self.f1c,
                value3: 0, // func_00614168: the live objects of status 3-4 made here (the game's are 2)
                pad6: Pad([0; 2]),
                value: self.value,
                data: self.world_value,
            }),
            vec![(6..8, OPAQUE)],
            "ClientState",
        )
    }

    fn client_update(&self) -> Out {
        dme_out(
            Dme::ClientUpdate(ClientUpdate {
                client: self.me.unwrap_or(0),
                pad1: Pad([0; 7]),
                w: [self.my_object, self.first_object, self.n_objects, self.first_stream, self.n_streams],
                pad12: Pad([0; 4]),
                // the join name (zNetJoin's account name, empty here: its NUL), its tail never written
                name: Str([0; 14]),
            }),
            vec![(1..8, OPAQUE), (0x12..0x16, OPAQUE), (0x17..0x24, OPAQUE)],
            "ClientUpdate",
        )
    }

    /// The key datagram acked (rt_p2p's connection up, the joiner's table in state 0): the tag.
    pub fn key_acked(&mut self) -> Vec<Out> {
        if self.tag_sent {
            return vec![];
        }
        self.tag_sent = true;
        let mut out = vec![];
        if self.p2p_master {
            // (lane n12) func_0063ACA0's state-7 arm: the entry to state 3; the local's Info only when the local is
            // not entry 0 (it is); no other peer in state 3; the peer's own Info (func_0063B5D0: memset, the magic,
            // the index, its address and port from RT's connection, the second connection none -- empty --, its
            // public key KM_GetPublicKey's, none yet: zeros) with bJoined 1, to it; then the tag
            let (addr, port) = self.peer.clone().unwrap_or_default();
            let mut a = [0u8; 16];
            let n = addr.len().min(15);
            a[..n].copy_from_slice(&addr.as_bytes()[..n]);
            let info = p2p::Info {
                address: Str(a),
                address2: Str([0; 16]),
                port,
                port2: 0,
                index: self.peer_index as i32,
                local: 0,
                joined: 1,
                x2e: [0; 2],
                key: [0; 64],
            };
            out.push(p2p_out(p2p::Msg::Info(Box::new(info)), vec![], "p2p info"));
        }
        out.push(p2p_out(p2p::Msg::Tag { tag: self.tag, pad: Pad([0; 3]) }, vec![(5..8, OPAQUE)], "p2p tag"));
        out
    }

    /// One of rt_p2p's messages in.
    pub fn p2p(&mut self, m: &p2p::Msg) -> Vec<Out> {
        match m {
            p2p::Msg::Info(i) if i.joined != 0 && self.me.is_none() => {
                // func_0063B9A0: KM_SetLocalClientID(-1, nIndex); then the peer layer's join (func_00617060)
                self.me = Some(i.index as u8);
                self.state = 2;
                vec![]
            }
            // (lane n12) the master's table (state 7) hears a peer ready: pfnLeave(nIndex, 0) -- DME's func_0061D7A8
            // event 0: the world's field_440 up, func_00614B18 for that index
            p2p::Msg::Ready if self.p2p_master => {
                let c = self.peer_index;
                self.connects(c)
            }
            p2p::Msg::Tag { tag, .. } => {
                let mut out = vec![];
                if self.me.is_some() && !self.ready && !self.p2p_master {
                    // func_0063BED0: the entry in state 5, a peer in state 3/4: ready
                    self.ready = true;
                    out.push(p2p_out(p2p::Msg::Ready, vec![], "p2p ready"));
                }
                // (lane n12) pfn1B4 (DME's func_0061D9B8): a nonzero tag from a peer while this client has joined (the
                // joined flag) -- a ClientUpdate to it (func_00612AB0): the master's second at the joiner's tag 1
                if *tag != 0 && self.joined {
                    out.push(self.client_update());
                }
                out
            }
            _ => vec![],
        }
    }

    /// `zNetJoin` (`func_00618B38`): state 3, the objects and streams asked, the announcement to each connected client.
    pub fn net_join(&mut self, objects: u8, streams: u8) -> Vec<Out> {
        self.state = 3;
        self.f18 = objects;
        self.f1c = streams;
        self.my_object = 0; // NetCreateClient
        self.n_objects = objects as u16;
        self.first_object = 4096;
        self.first_stream = 2048;
        self.n_streams = streams as u16;
        let n = self.remotes.values_mut().filter(|r| r.connected).map(|r| r.state = 0).count();
        let me = self.me.unwrap_or(0);
        (0..n).map(|_| dme_out(Dme::StateReply(StateReply { state: 3, client: me, value1: objects, value2: streams }), vec![], "StateReply")).collect()
    }

    /// One of DME's records in, from client `from`.
    pub fn record(&mut self, from: u8, r: &Record) -> Vec<Out> {
        let Record::Dme(d) = r else { return vec![] };
        let me = self.me.unwrap_or(0);
        let mut out = vec![];
        match d {
            Dme::ClientConnects(c) if Some(c.client) != self.me => {
                out.extend(self.connects(c.client));
            }
            Dme::ClientState(s) => {
                let my_state = self.state;
                let Some(rm) = self.remotes.get_mut(&s.client).filter(|r| r.connected) else { return out };
                rm.state = s.state;
                if s.value != 0 {
                    rm.value = s.value;
                }
                if s.state == 5 {
                    self.master = Some(s.client);
                }
                if !rm.reported {
                    rm.reported = true;
                    if my_state == 3 {
                        rm.state = 0;
                        out.push(dme_out(Dme::StateReply(StateReply { state: 3, client: me, value1: self.f18, value2: self.f1c }), vec![], "StateReply"));
                    }
                }
            }
            Dme::StateReply(s) => {
                if self.remotes.get(&s.client).is_some_and(|r| r.connected) {
                    out.push(self.client_state());
                    // (lane n12) func_0061F410 on a master in state 5: func_0061FE18 -- the client's record made,
                    // its object block the first free past ours (GetFreeNetObjectBlock: 100 here), no streams asked
                    // (none given); JoinAccept {CurrentNetTime, the blocks}; the delay value (func_00620008: one past
                    // the largest client nValue) kept as the client's and sent; three timebase pings (DME's ping
                    // slots: the sender's)
                    if self.state == 5 && self.p2p_master {
                        let objects = if s.value1 != 0 { self.first_object + self.n_objects } else { 0 };
                        out.push(dme_out(Dme::JoinAccept(JoinAccept { time: self.now as i32, objects, streams: 0 }), vec![], "JoinAccept"));
                        let delay = self.remotes.values().map(|r| r.value).chain([self.value]).max().unwrap_or(0) + 1;
                        if let Some(rm) = self.remotes.get_mut(&s.client) {
                            rm.value = delay;
                        }
                        out.push(dme_out(Dme::WorldValue(delay), vec![], "WorldValue"));
                    }
                }
            }
            Dme::JoinAccept(j) => {
                self.state = 4;
                out.push(self.client_state());
                self.master = Some(from);
                self.joined = true;
                self.first_object = j.objects;
                self.first_stream = j.streams;
                out.push(self.client_update());
                self.my_object = 4096; // MyClientJoins: DME_NO_OBJECT
                out.push(self.client_update());
                out.push(p2p_out(p2p::Msg::Tag { tag: 1, pad: Pad([0; 3]) }, vec![(5..8, OPAQUE)], "p2p tag"));
            }
            Dme::WorldValue(v) => {
                if self.master.is_some() {
                    self.value = *v;
                    out.push(self.client_state());
                }
            }
            Dme::ClientUpdate(u) if (4..=5).contains(&self.state) && Some(u.client) != self.me => {
                let rm = self.remotes.entry(u.client).or_default();
                if !rm.joined {
                    rm.joined = true;
                    rm.owed = true;
                    out.push(self.client_update());
                }
            }
            _ => {}
        }
        out
    }

    /// The game's `zNetCreateObject` (`func_006199D0`): the next free index of this client's block, at net time `now`.
    pub fn create(&mut self, class: u8, name: &[u8], data: Vec<u8>, now: i32, taken: bool) -> u16 {
        let index = self.next_index();
        let n = crate::schema::class(class).map_or(0, |c| c.fields.len());
        let old = vec![0; data.len()];
        self.objects.push(Object { index, class, name: name.to_vec(), data, created: now, taken, sent: false, old, stamped: vec![0; n], head: None });
        index
    }

    /// (lane n12) A made object's head words (`field_03`, status, owner) as the game's call gave them.
    pub fn set_head(&mut self, index: u16, x03: u8, status: u8, owner: i16) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.index == index) {
            o.head = Some((x03, status, owner));
        }
    }

    /// The index the next `zNetCreateObject` takes (`func_006199D0`: the first free of this client's block).
    pub fn next_index(&self) -> u16 {
        (self.first_object..self.first_object + self.n_objects).find(|i| !self.objects.iter().any(|o| o.index == *i)).unwrap_or(0)
    }

    /// `nMyObject`.
    pub fn my_object(&self) -> u16 {
        self.my_object
    }

    /// `NetSetMyClientObject` (`func_00612D80`).
    pub fn set_my_object(&mut self, index: u16) -> Vec<Out> {
        self.my_object = index;
        if (4..=5).contains(&self.state) { vec![self.client_update()] } else { vec![] }
    }

    fn full_update(&self, o: &Object) -> Out {
        let mut name = [0u8; 16];
        let n = o.name.len().min(15);
        name[..n].copy_from_slice(&o.name[..n]);
        let me = self.me.unwrap_or(0);
        let (x03, status, owner) = o.head.unwrap_or((1, 2, me as i16));
        let head = FullHead {
            creator: me,
            class: o.class,
            x02: 0,
            x03,
            status,
            pad5: Pad([0; 1]),
            owner,
            index: o.index,
            pad0a: Pad([0; 2]),
            x0c: o.created,
            x10: 0,
            name: Str(name),
        };
        let mut holes = vec![(5..6, OPAQUE), (10..12, OPAQUE), (0x14 + n + 1..0x24, OPAQUE)];
        if o.taken {
            holes.push((0x24..0x24 + o.data.len(), GAME_DATA));
        }
        dme_out(Dme::FullUpdate(FullUpdate { head, data: o.data.clone() }), holes, "FullUpdate")
    }

    /// `func_0061BA10` at a NetUpdate (the joined flag set): each object never sent whole, to all; else to each client
    /// owed; the debts cleared.
    /// `now` is `CurrentNetTime`: a full update stamps every field's `pnSent` (to all, `pOld` takes the bytes too).
    pub fn object_pass(&mut self, now: u32) -> Vec<Out> {
        if !self.joined {
            return vec![];
        }
        let mut out = vec![];
        let owed = self.remotes.values().filter(|r| r.owed).count();
        for i in 0..self.objects.len() {
            if !self.objects[i].sent {
                let o = &mut self.objects[i];
                o.sent = true;
                o.old = o.data.clone();
                o.stamped.iter_mut().for_each(|s| *s = now);
                out.push(self.full_update(&self.objects[i]));
                continue;
            }
            for _ in 0..owed {
                self.objects[i].stamped.iter_mut().for_each(|s| *s = now);
                out.push(self.full_update(&self.objects[i]));
            }
        }
        for r in self.remotes.values_mut() {
            r.owed = false;
        }
        out
    }

    /// (lane n13) The game's `NetFreeObject` on an object this client made (dme.c -> `func_006161D0`: its creator is us
    /// -> `NetFreeLocalObject`): `NetFreeRemoteObject` frees it here (its status no longer 2, so the next
    /// `zNetCreateObject` may take its index again, and no pass sends it), then `func_00615DE0(80, world, -1,
    /// data_00686A30, 2, &index)` tells every client -- class 80 (RT's type 6, reliable and sequenced), the index alone.
    /// Answers nothing for an object not made here (a remote one is only freed: `NetFreeRemoteObject`, no message).
    pub fn free(&mut self, index: u16) -> Vec<Out> {
        let Some(k) = self.objects.iter().position(|o| o.index == index) else { return vec![] };
        self.objects.remove(k);
        vec![dme_out(Dme::ObjectFree(index), vec![], "ObjectFree")]
    }

    /// The game's bytes of a made object now (the caller's, e.g. `UpdateLocalPersona`'s writes).
    pub fn set_data(&mut self, index: u16, data: &[u8]) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.index == index)
            && o.data.len() == data.len()
        {
            o.data.copy_from_slice(data);
        }
    }

    /// The object of a class and name made here, if any.
    pub fn object(&self, class: u8, name: &[u8]) -> Option<&Object> {
        self.objects.iter().find(|o| o.class == class && o.name == name)
    }

    /// `func_0061A6D8` -> `func_0061A488` over object `index` at `CurrentNetTime` `now`: each field whose interval has
    /// passed (`pnSent + nInterval >= now` holds it back) and whose bytes differ from those last sent
    /// (`func_0061B2A0` -> `func_0061ACF0`: every element compared, the classes' LAN fields being "any change"), while
    /// the update stays under 511 bytes: its id and bytes; the bytes kept, the time stamped. Answers the update's
    /// pairs (`field out`'s), or `None` for none -- or for a class with a threshold or compare-function field (the
    /// SealState's: [`crate::send::Change`], not this module's).
    pub fn field_pass(&mut self, index: u16, now: u32) -> Option<(u8, u8, Vec<u8>)> {
        let o = self.objects.iter_mut().find(|o| o.index == index && o.sent)?;
        let sched = crate::send::SCHEDULES.get(o.class as usize)?;
        // (lane n21) the SealState's position compare (`func_002BD270`) is written: [`position_changed`]; a delta
        // threshold still refuses
        if sched.iter().any(|f| matches!(f.change, crate::send::Change::Delta(_))) {
            return None;
        }
        let (mut pairs, mut n, mut len) = (vec![], 0u8, 4usize);
        for (i, r) in o.ranges().into_iter().enumerate() {
            let changed = match sched[i].change {
                crate::send::Change::Compare if r.len() == 4 => {
                    let f = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
                    position_changed(f(&o.data[r.clone()]), f(&o.old[r.clone()]), [0, 0])
                }
                _ => o.data[r.clone()] != o.old[r.clone()],
            };
            if len >= 511 || o.stamped[i].wrapping_add(sched[i].rate) >= now || !changed {
                continue;
            }
            if 510 - len < r.len() + 1 {
                continue;
            }
            pairs.push(i as u8);
            pairs.extend_from_slice(&o.data[r.clone()]);
            len += 1 + r.len();
            n += 1;
            let new = o.data[r.clone()].to_vec();
            o.old[r].copy_from_slice(&new);
            o.stamped[i] = now;
        }
        (n > 0).then(|| (o.class, n, pairs))
    }

    /// (lane n29) `func_0061BA10`'s pass on an object never sent whole, with no one to send it to: sent, its bytes the
    /// pass's `pOld`, every field stamped `now` (as [`Client::object_pass`] does to all). False if it is not unsent.
    pub fn take_whole(&mut self, index: u16, now: u32) -> bool {
        let Some(o) = self.objects.iter_mut().find(|o| o.index == index && !o.sent) else { return false };
        o.sent = true;
        o.old = o.data.clone();
        o.stamped.iter_mut().for_each(|s| *s = now);
        true
    }

    /// (lane n21) Lay `bytes` over field `id`'s range of object `index` (the game's write of one field).
    /// (lane n35) A field update of object `index` sent as the record has it (`pairs`: field id, bytes): its data, the
    /// pass's copy and stamps as DME's own pass would leave them.
    pub fn record_sent(&mut self, index: u16, pairs: &[u8], now: u32) {
        let Some(o) = self.objects.iter_mut().find(|o| o.index == index && o.sent) else { return };
        let ranges = o.ranges();
        let mut i = 0;
        while i < pairs.len() {
            let Some(r) = ranges.get(pairs[i] as usize).cloned() else { return };
            let Some(b) = pairs.get(i + 1..i + 1 + r.len()) else { return };
            o.data[r.clone()].copy_from_slice(b);
            o.old[r].copy_from_slice(b);
            o.stamped[pairs[i] as usize] = now;
            i += 1 + b.len();
        }
    }

    /// (lane n35) Objects of `class` taken from the record become the caller's (their bytes as the record left them).
    pub fn untake(&mut self, class: u8) {
        for o in self.objects.iter_mut().filter(|o| o.class == class) {
            o.taken = false;
        }
    }

    pub fn set_field(&mut self, index: u16, id: u8, bytes: &[u8]) {
        if let Some(o) = self.objects.iter_mut().find(|o| o.index == index)
            && let Some(r) = o.ranges().get(id as usize).cloned()
            && r.len() == bytes.len()
        {
            o.data[r].copy_from_slice(bytes);
        }
    }

    /// Whether an object pass would send anything.
    pub fn pass_due(&self) -> bool {
        self.joined && (self.objects.iter().any(|o| !o.sent) || self.remotes.values().any(|r| r.owed) && !self.objects.is_empty())
    }
}

/// (lane n21, from lane n6's `lan::local::position_changed`) `func_002BD270`: the SealState position's change -- more
/// than 4 sent; any other change only while `ctl`, the two bytes it reads at 0x7a and 0x7c of `zNetGetObject(index)
/// ->m_data`, are both zero. Every record reads them 0 (lane n6: 166 position sends, none held back, 51 of them under 4
/// with throttle 0 at 1.0): the callers pass [0, 0], the measured value.
pub fn position_changed(new: f32, old: f32, ctl: [u8; 2]) -> bool {
    let d = (new as f64 - old as f64).abs();
    if d > 4.0 {
        return true;
    }
    d != 0.0 && ctl[0] as i8 as f32 == 0.0 && ctl[1] as i8 as f32 == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (lane n29) The new session master's game object (ctc4/1's 103): made after the update that closed the connection,
    /// taken whole by the next update with no one to send it to (16858), its winner written a frame later -- field 9
    /// is FLASH80 (50 ms): held at the next update (34 ms), sent at the one after (67 ms), the record's `16862 field out
    /// 103 class 4 n 1 0908`. Negative: without the whole pass the field pass sends nothing.
    #[test]
    fn unconnected_game_object_rate() {
        let size = crate::recv::field_range(4, 14).unwrap().end;
        let r9 = crate::recv::field_range(4, 9).unwrap();
        let mut data = vec![0u8; size];
        data[r9.start] = 64;
        let mut cl = Client::host([10, 0, 0, 2], 3658, ("10.0.0.1:3658".into(), 3658));
        let i = cl.create(4, b"GameObject", data.clone(), 223325, false);
        assert_eq!(cl.field_pass(i, 223358), None, "never sent whole: no field pass");
        assert!(cl.take_whole(i, 223358));
        assert!(!cl.take_whole(i, 223358), "taken once");
        cl.set_field(i, 9, &[8]);
        assert_eq!(cl.field_pass(i, 223392), None, "34 ms after the stamp: held by the 50 ms rate");
        assert_eq!(cl.field_pass(i, 223425), Some((4, 1, vec![9, 8])));
        assert_eq!(cl.field_pass(i, 223458), None, "unchanged since");
    }
}
