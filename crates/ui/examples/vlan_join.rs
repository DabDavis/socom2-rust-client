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
//! (lane n12) `dme` makes them by default (lane n11's `dme-own`): each update's object pass runs after the frame that
//! ran the update -- its callbacks' persona bytes in, the menus' after it -- and the blather's bytes are the front
//! end's too (dlgNetLogin's PERSISTENT UIVARs).
//! (lane n14) `vlan_join DIR RECORD dme CENSUS`: RECORD a clock record (socom-port `PLAT_NET_CLOCK=2`) and CENSUS its
//! census (lane n14's census.py): every `time net` the send side runs is `ui::netclock`'s over the front end's own
//! frames, the record's only where an update's reads are not modelled (named), DME set the time, or past the front end.
//! (lane n15) RT's reads through the front end are the model's, not the record's `call sceBInetRecvFrom` lines (now the
//! comparison): DME's updates are the frames' starts and, in a frame that spins fields inside one call (DME's blocking
//! connect), every field but its last; RT reads each datagram at the first update at or after its arrival (both qck7
//! records, every read) -- the front end's, the send side's and the census's (`Driver::read`) alike.
//! Usage: `vlan_join DIR RECORD [lobby|dme] [CENSUS]` (DIR the port's PLAT_NET_LAN directory, instance 0 listening on DIR/lan.sock;
//! RECORD instance 1's run.log, PLAT_ZANIM_TRACE=4). Prints what the port sent as `[net] F in ...` lines on stdout,
//! a summary on stderr.
use std::collections::{BTreeMap, VecDeque};
use std::os::unix::net::UnixStream;

use net::vlan::{Dgram, Peer};
use ui::fe::record::{Frame, parse};

/// The kinds made here: a refresh broadcast (18 bytes to .255) and an info request (22 bytes, id 0x021a); (lane n13)
/// on the host a refresh's answer (ServerResponse, 22 bytes, DME column 0x14) and a game info (414 bytes, app 0x1b).
fn generated_kind(d: &Dgram) -> Option<&'static str> {
    if d.dst[3] == 255 && d.data.len() == 18 {
        Some("refresh")
    } else if d.data.len() == 22 && d.data[12..14] == [2, 0x1a] {
        Some("info request")
    } else if d.data.len() == 22 && d.data[12..14] == [0, 0x14] {
        Some("server response")
    } else if d.data.len() == 414 && d.data[12..14] == [2, 0x1b] {
        Some("game info")
    } else {
        None
    }
}

/// (lane n13) A host's game info carries the UI variables' string pool past `m_name`'s NUL (CopyField's 64): those
/// bytes are the record's (the same kind, in order), the rest made.
const NAME_AT: usize = 14 + 0x4c;

/// (lane n23) Where the play's own SEAL's object comes from, by index (a tick, or a `time net` of the record's trace).
pub type SealSrc = Box<dyn FnMut(usize) -> Option<Vec<u8>> + Send>;

/// (lane n23) Where the remote SEAL's object goes as this side's receiving half holds it, with the remote SealState's
/// bytes (None before the port's SEAL is made here) and DME's net time. (lane n28) Called at each update's `time net` (its
/// reads taken, its net time set) and numbered by the FRAME whose tick reads it: the record's S line of frame k comes
/// before the update that ends frame k, so frame k sees the update that asked the play's own SEAL for tick k - 1 --
/// numbered `k`; an update before the first tick 0 (called only once the remote SEAL exists). n23-n27 called it at the
/// update's start numbered by tick: the reads of frame k's closing update with the net time before them -- the joiner's
/// remote a tick ahead after every read.
///
/// (lane n35) With the ids of the fields the updates since the last call carried for it (`Event::Update`'s, -1 its
/// create): RemoteSealUpdateCallback applies only those -- every field each update re-killed a respawned SEAL from the
/// dead health bytes the object still held.
pub type RemoteSink = Box<dyn FnMut(usize, Option<Vec<u8>>, u32, Vec<i32>) + Send>;

/// (lane n29) The play's `mp_winner` valve by tick index, as the frame of that tick STARTS (blocking until given):
/// CMission::Tick's UpdateLocalGame writes it into the session master's game object (`m_1e`) before the frame's
/// objectives run, so the update after tick k carries the value frame k began with.
///
/// (lane n35) The play's whole UpdateLocalGame as the frame starts ([`GameState`]): on the session master its game object's
/// round fields (the flags' major state and team counts, the round count, the winner, the scores) laid over the object;
/// the rest the front end's.
pub type GameSrc = Box<dyn FnMut(usize) -> Option<GameState> + Send>;

/// (lane n35) What the play's UpdateLocalGame writes into the game object (fts_net_game.cpp), the rest of it the front
/// end's: the flags' `m_b1` (`m_net_start_flag`: st_load's 2, then CMission::Tick's 1 AFTER its first UpdateLocalGame -- the
/// record's 11394 sends 2, 11397 1), `m_b3` (the major game state), `m_b17` / `m_b21` (aiteam_00 / aiteam_08, four bits each); `m_1c` the
/// round count (`m_11c`), `m_1e` mp_winner, `m_1f` / `m_20` the scores (`m_120` / `m_124`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GameState {
    pub start: u8,
    pub major: u8,
    pub teams: [u8; 2],
    pub round_count: u8,
    pub winner: u8,
    pub scores: [u8; 2],
    /// (lane n35) `m_launch_time` set (func_002A6C50: `zNetGetTime()`): the object's `m_10` (field 3) the harness's DME
    /// net time at that update
    pub launch: bool,
}

/// (lane n35) What the play's round end leaves for the updates inside the pause between two rounds (CMPExitState's
/// frames, played by no tick here): the game object after the master's ReplayMission (`MPMajorGameState(5)`, then
/// UpdateLocalGame) and after CMPExitState::Tick's OnMissionStart (func_002A6C50's UpdateLocalGame), and the SEAL
/// RemoteRespawn made (UpdateLocalSeal's object). When inside the pause each applies is the record's (its
/// `ReplayMission` / `state major 5` line, then its first `[sim] Wk` line -- ResetAmmo's): the countdown's frames ride the
/// port's wall-clock dT, as the play's frames take the record's.
#[derive(Clone, Debug, Default)]
pub struct Pause {
    pub replay: Option<GameState>,
    pub start: Option<GameState>,
    /// (lane n36) The player's SealState as CMPExitState::Init's UpdateLocalSeal leaves it (the round's credit and the game's
    /// stats in): the updates from the stats screen's opening to the respawn.
    pub exit: Option<Vec<u8>>,
    pub seal: Option<Vec<u8>>,
}

/// (lane n35) The play's [`Pause`] after tick k (blocking until the play has ticked k): None when no round ended there.
pub type PauseSrc = Box<dyn FnMut(usize) -> Option<Pause> + Send>;

impl GameState {
    /// The object's fields as (id, bytes), its flags word `flags` (the object's) with the round's bits laid in; `now` DME's
    /// net time (the launch's, when [`GameState::launch`]).
    pub fn fields(&self, flags: u32, now: u32) -> Vec<(u8, Vec<u8>)> {
        let mut f = flags & !(3 << 1) & !(0xf << 3) & !(0xf << 17) & !(0xf << 21);
        f |= (self.start as u32 & 3) << 1 | (self.major as u32 & 0xf) << 3 | (self.teams[0] as u32 & 0xf) << 17 | (self.teams[1] as u32 & 0xf) << 21;
        let mut v = vec![(4, f.to_le_bytes().to_vec()), (7, vec![self.round_count]), (9, vec![self.winner]), (10, vec![self.scores[0]]), (11, vec![self.scores[1]])];
        if self.launch {
            v.push((3, now.to_le_bytes().to_vec()));
        }
        v
    }
}

/// (lane n35) The game object the receiving half holds (a client's: the session master's), numbered by the frame that reads
/// it (as [`RemoteSink`]'s states): RemoteGameUpdateCallback's input.
pub type GameSink = Box<dyn FnMut(usize, Vec<u8>) + Send>;

/// (lane n33) (With a [`HitSrc`] the [`RemoteSink`] is also called with `now` u32::MAX and no object, numbered k + 1,
/// at the start of the update after tick k: no more states numbered k come -- not a state.)
/// (lane n33) The play's Hit messages by tick index: those its rounds reported in the frames up to and including that
/// tick's (ReportWeaponHitDamage -> SendHitMessage, each the 8 bytes), not given before -- blocking until the frame is
/// done; None once the play's ticks are over. Queued in the update after the tick, in place of the record's.
pub type HitSrc = Box<dyn FnMut(usize) -> Option<Vec<Vec<u8>>> + Send>;

/// (lane n33) The Hits the receiving half handed HitPacketHandler in an update, numbered as [`RemoteSink`]'s call of
/// that update (the frame whose tick sees them) -- sent before that call. (lane n37) With them, in arrival order, the
/// update's pickups (`Wep PU`, `Wep Ammo PU`: the other side's dead SEAL's kit, CreateNetWeaponPickup /
/// CreateNetAmmoPickup) -- every message a `Msg::Hit`, `Msg::WepPu` or `Msg::WepAmmoPu`.
pub type HitSink = Box<dyn FnMut(usize, Vec<net::app::Msg>) + Send>;

/// (lane n35) The Push Blends the receiving half took in an update (`PushBlendPacketHandler`'s input: the other side's SEAL's
/// damage and death anims, WeaponHitAnim's message), numbered as [`HitSink`]'s -- the frame whose tick sees them.
pub type BlendSink = Box<dyn FnMut(usize, Vec<net::app::PushBlend>) + Send>;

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
    /// (lane n13) Standing in for the session master.
    host: bool,
    /// (lane n17) The record's sends replaced by the model's where it made the update (CENSUS given).
    resend: Option<ui::netclock::Resend>,
    /// (lane n21) The play's own SEAL: its SealState object as each update finds it (one entry a `time net`, in order;
    /// `None` before the SEAL is up), laid over the object (`Sender::set_field`) at the update's first event.
    seal: Option<VecDeque<Option<usize>>>,
    /// (lane n35) each update's place in a pause between rounds (0 none, (lane n36) 1 after CMPExitState::Init, 2 after the
    /// master's ReplayMission, 3 after the respawn), popped with `seal`; the play's [`Pause`] and where it comes from
    phases: VecDeque<u8>,
    pause_src: Option<PauseSrc>,
    pause: Option<(usize, Option<Pause>)>,
    /// (lane n23) The feed's source: the object for an entry of `seal` (a tick of the SEAL, or an update of the record's
    /// trace) -- a file read whole, or the SEAL ticked in this process (`run`'s stream: blocks until that tick is made).
    seal_src: Option<SealSrc>,
    seal_applied: bool,
    /// (lane n29) The play's `mp_winner` by tick ([`GameSrc`]); the session master's game object once this side became
    /// master (its index), and the bytes it is made from (pending until the update that closed the connection is done)
    game_src: Option<GameSrc>,
    /// (lane n35) the game object received ([`GameSink`]), by the frame that reads it
    game_sink: Option<GameSink>,
    /// (lane n33) the play's Hits ([`HitSrc`]): the record's own `msg out Hit` lines dropped when given
    hit_src: Option<HitSrc>,
    hits_sent: usize,
    /// (lane n33) the Hits taken in since the last `time net`, and where they go
    hits_in: Vec<net::app::Msg>,
    hit_sink: Option<HitSink>,
    hits_handed: usize,
    /// (lane n35) the Push Blends taken in since the last `time net`, and where they go
    blends_in: Vec<net::app::PushBlend>,
    blend_sink: Option<BlendSink>,
    game_obj: Option<u16>,
    takeover: Option<Vec<u8>>,
    /// (lane n23) The receiving half (`net::recv::Feed`'s session and DME object table): the port's datagrams as RT reads
    /// them, this side's sends for the session's keys and its own client index.
    rx: net::recv::Feed,
    remote: Option<RemoteSink>,
    /// (lane n35) the objects' field updates read since the last state handed (index, field id)
    fields_in: Vec<(u16, i32)>,
    /// the receiving half's tally: datagrams in taken / not decoded, out taken / not decoded, the first failures,
    /// the sink's calls with and without the remote SEAL
    rx_tally: [usize; 6],
    rx_fail: Vec<String>,
}

impl Live {
    /// (lane n23) The datagram RT reads next (the queue's front), taken in by the receiving half.
    fn take_in(&mut self) {
        let Some(d) = self.ins.front() else { return };
        match self.rx.session.decode(d.peer(), &d.bytes) {
            Ok(g) => {
                self.rx_tally[0] += 1;
                for e in self.rx.rx.datagram(d.peer(), &g) {
                    match e {
                        net::recv::Event::Msg(m @ (net::app::Msg::Hit(_) | net::app::Msg::WepPu(_) | net::app::Msg::WepAmmoPu(_))) => self.hits_in.push(m),
                        net::recv::Event::Msg(net::app::Msg::PushBlend(m)) => self.blends_in.push(m),
                        net::recv::Event::Update { index, field, .. } => self.fields_in.push((index, field)),
                        _ => {}
                    }
                }
            }
            Err(e) => {
                self.rx_tally[1] += 1;
                if self.rx_fail.len() < 4 {
                    self.rx_fail.push(format!("in, field {}: {e:?}", d.field));
                }
            }
        }
    }
}

/// (lane n23) The remote SealState (class 0, another client's) as the receiving half holds it.
fn remote_seal(rx: &net::recv::Receiver) -> Option<(u16, Vec<u8>)> {
    let me = rx.my_client? as i32;
    rx.objects.iter().find(|(_, o)| o.class == 0 && o.owner != me).map(|(&i, o)| (i, o.data.clone()))
}

struct Harness {
    peer: Peer<UnixStream>,
    /// (lane n13) This side's address: 10.0.0.2 standing in for the joiner (instance 1), 10.0.0.1 for the host.
    me: [u8; 4],
    /// (lane n13) The host has made its DME world (`LanSend::Host`): a refresh read is answered.
    hosting: bool,
    /// (lane n13) Info requests read (their fields), each answered by the front end's next `LanSend::GameInfo`.
    asked: VecDeque<u32>,
    /// (lane n13) The record's game infos in order: the string pool's bytes past `m_name`'s NUL.
    pool: VecDeque<Vec<u8>>,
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
    /// The socket's queue: datagrams delivered and not yet read by RT, with their arrival fields.
    queue: VecDeque<(u32, Dgram)>,
    /// (lane n15) DME's update fields through the front end, as the frames give them: each frame's start and, in a
    /// frame that spins fields inside one call (DME's blocking connect), every field but its last. RT reads each
    /// datagram at the first of them at or after its arrival (both qck7 records, every read); past the front end
    /// the record's reads.
    ups: Vec<u32>,
    /// The send side's reads made through `ups[..sread_at]`, made and the record's (field, bytes) -- the
    /// comparison; the front end's likewise.
    sread_at: usize,
    reads: [Vec<(u32, usize)>; 4],
    /// The next field to move (`lead_one`: this side's list out, then the peer's in); `held` the field whose list
    /// goes out next.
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
    /// (lane n12) A frame's datagrams that arrived at its closing field and are read in the next frame (their lines,
    /// the record's): taken from the live port before the next frame's own.
    owed: Vec<String>,
    /// (lane n12) What the menus handed the network after an update (by the frame's last field): the game's calls
    /// after `zNetUpdate` (CreateLocalPersona's objects, UpdateLocalPersona's bytes), so they reach the send side
    /// once the frame's own events have run (the update's, a blocking call's spin inside the menus) -- DME's state
    /// as the menus see it, read at the next update.
    menu: Vec<(u32, ui::lan::LanSend)>,
    /// (lane n12) The front end's last field: past it (the load, not Rust's yet) our objects' field updates are the
    /// record's `field out` lines again.
    own_until: u32,
    /// (lane n14) DME's net time from the front end's own frames (`ui::netclock`; CENSUS given): each `time net` the
    /// send side runs is the model's, the record's the comparison.
    clock: Option<ui::netclock::Driver>,
    visits: u64,
    frame_field: u32,
    /// `time net`s run: made, taken (some reads the record's), set by DME, past the front end (the record's); and
    /// those differing from the record's.
    times: [usize; 4],
    times_differ: Vec<String>,
}

impl Harness {
    /// (lane n14) An event with its net time the model's (CENSUS given), the record's past the model.
    fn clocked(&mut self, e: &net::record::Event, t: Option<u32>) -> (net::record::Event, Option<u32>) {
        let Some(d) = self.clock.as_mut() else { return (e.clone(), t) };
        d.upto(e.field());
        let m = d.time(e.field());
        match e {
            net::record::Event::TimeNet { field, time } => {
                let i = match m.map(|x| x.1) {
                    Some(ui::netclock::How::Made) => 0,
                    Some(ui::netclock::How::Taken) => 1,
                    Some(ui::netclock::How::DmeSet) => 2,
                    None => 3,
                };
                self.times[i] += 1;
                let mine = m.map_or(*time, |x| x.0);
                if mine != *time && self.times_differ.len() < 8 {
                    self.times_differ.push(format!("field {field}: made {mine}, the record's {time}"));
                }
                (net::record::Event::TimeNet { field: *field, time: mine }, t)
            }
            _ => (e.clone(), t.map(|x| m.map_or(x, |y| y.0))),
        }
    }

    fn recv_one(&mut self) {
        // (lane n31) a peer that quit: the end of the stream, or (a leader writes first) the connection reset
        let got = match self.peer.recv() {
            Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe) => None,
            r => r.expect("the port's list"),
        };
        match got {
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

    /// (MODE dme) The send side's datagrams for `field`: its events through the field before (a console's sends during
    /// field F-1 reach the virtual LAN at the vertical blank F -- every `rt_comm_send_to` of the records is `out` one
    /// field later), so a frame's update at F-1 runs here only after the frame that ran it (lane n12: the update's
    /// callbacks are the frame's, its object pass reads what they wrote).
    fn run_sender(&mut self, field: u32) {
        if let Some(mut l) = self.send.take() {
            while l.at < l.events.len() && l.events[l.at].0.field() < field {
                if l.events[l.at].0.field() > self.own_until {
                    // (lane n21) past the front end only the play's own SEAL stays this side's
                    if l.seal.is_some() {
                        l.sender.own_only = Some(0);
                    } else {
                        l.sender.own_fields = false;
                    }
                }
                let (ev, t) = l.events[l.at].clone();
                // (lane n15) RT's reads through the front end by the rule (`ups`), the record's the comparison; each
                // update's before the first line at or after its field
                if let net::record::Event::Recv { field: f, n } = ev
                    && n > 0
                    && self.ups.last().is_some_and(|u| f <= *u)
                {
                    self.reads[1].push((f, n));
                    l.at += 1;
                    continue;
                }
                while self.sread_at < self.ups.len() && self.ups[self.sread_at] <= ev.field() {
                    let u = self.ups[self.sread_at];
                    while l.ins.front().is_some_and(|d| d.field <= u) {
                        let n = l.ins.front().unwrap().bytes.len();
                        if let Some(d) = self.clock.as_mut() {
                            d.read(u, &l.ins.front().unwrap().bytes);
                        }
                        self.reads[0].push((u, n));
                        l.take_in();
                        l.sender.event(&net::record::Event::Recv { field: u, n }, &mut l.outs, &mut l.ins, None);
                    }
                    self.sread_at += 1;
                }
                // (lane n17) RT's flush in a connected update the model made: its sends the model's (`Resend`), the
                // record's `rt_comm_send_to` lines dropped there
                let evs = match (self.clock.as_mut(), l.resend.as_mut()) {
                    (Some(d), Some(rs)) => {
                        d.upto(ev.field());
                        rs.feed(d, &ev, t)
                    }
                    _ => vec![(ev, t)],
                };
                for (ev, t) in evs {
                    self.send = Some(l);
                    let (ev, t) = self.clocked(&ev, t);
                    l = self.send.take().unwrap();
                    // (lane n14) DME's seed from the clock, once the first update placed it: the key exchange's words
                    if l.sender.mt.is_none() {
                        if let Some(seed) = self.clock.as_ref().and_then(|d| d.seed.as_ref()) {
                            l.sender.mt = Some(net::mt::Mt::from_array(seed));
                        }
                    }
                    l.sender.gate_model = self.clock.as_ref().is_some_and(|d| d.flushes.contains_key(&ev.field()));
                    // (lane n21) UpdateLocalSeal's object, before the update's DME pass reads it
                    // (lane n34) the update's START (`Sender::starts_update`: its first receive, send, flush or field
                    // update), where zNetUpdate hands DME the messages queued since the last -- the play's Hits with them
                    let upd = matches!(ev, net::record::Event::FieldOut { .. } | net::record::Event::TimeNet { .. })
                        || l.sender.starts_update(&ev, &l.outs);
                    if upd && !l.seal_applied {
                        // (lane n33) the states numbered k closed first (the sink's `now` u32::MAX: this update makes k + 1)
                        // -- before anything here waits on the play's tick k: its frame k waits on this close at its start
                        // (the Hits of every update numbered k taken then) and before its rounds land
                        if let (Some(Some(k)), Some(sink), true) = (l.seal.as_ref().and_then(|q| q.front().copied()), l.remote.as_mut(), l.hit_src.is_some()) {
                            sink(k + 1, None, u32::MAX, vec![]);
                        }
                        // (lane n35) inside a pause between rounds: the play's Pause after the tick before it (asked once)
                        let phase = l.phases.front().copied().unwrap_or(0);
                        let mut pause = None;
                        if let (Some(Some(k)), true) = (l.seal.as_ref().and_then(|q| q.front().copied()), phase > 0) {
                            if l.pause.as_ref().is_none_or(|(at, _)| *at != k) {
                                let p = l.pause_src.as_mut().and_then(|src| src(k));
                                if p.is_none() {
                                    eprintln!("vlan_join: field {}: the record pauses between rounds after tick {k}, the play's round did not end there", ev.field());
                                }
                                l.pause = Some((k, p));
                            }
                            pause = l.pause.as_ref().and_then(|(_, p)| p.clone());
                        }
                        let respawned = match phase {
                            1 | 2 => pause.as_ref().and_then(|p| p.exit.clone()),
                            3 => pause.as_ref().and_then(|p| p.seal.clone()),
                            _ => None,
                        };
                        if let (Some(Some(k)), Some(src)) = (l.seal.as_ref().and_then(|q| q.front().copied()), l.seal_src.as_mut())
                            && let Some(obj) = respawned.or_else(|| src(k))
                        {
                            for f in lan::local::COMPUTED.iter().chain(&lan::local::LIFE) {
                                l.sender.set_field(0, f.id, &obj[f.offset..f.offset + f.size]);
                            }
                        }
                        // (lane n29) CMission::Tick's UpdateLocalGame: the game object's winner as the frame began
                        // (lane n35) the round's fields on the session master (the host's own object from the play's first
                        // update: the record's sends before it kept in its copy)
                        if let (Some(Some(k)), Some(src)) = (l.seal.as_ref().and_then(|q| q.front().copied()), l.game_src.as_mut())
                            && (l.game_obj.is_some() || l.host)
                            && let Some(g) = match (phase, pause.as_ref()) {
                                (2, Some(p)) if p.replay.is_some() => p.replay,
                                (3, Some(p)) if p.start.is_some() => p.start,
                                _ => src(k),
                            }
                        {
                            if l.game_obj.is_some() {
                                l.sender.set_field(4, 9, &[g.winner]);
                            } else {
                                l.sender.own_also(4);
                                let flags = l.sender.own_field(4, 4).map_or(0, |b| u32::from_le_bytes(b[..4].try_into().unwrap()));
                                for (id, b) in g.fields(flags, l.rx.rx.now) {
                                    l.sender.set_field(4, id, &b);
                                }
                            }
                        }
                        // (lane n33) the Hits the play's rounds reported up to this tick: SendHitMessage's
                        // zNetSendApplicationMessage(64, GameConnectionIndex, -1, PacketTypeHit, 8, &p, false), queued
                        if let (Some(Some(k)), Some(src)) = (l.seal.as_ref().and_then(|q| q.front().copied()), l.hit_src.as_mut())
                            && let Some(hits) = src(k)
                        {
                            for data in hits {
                                l.hits_sent += 1;
                                eprintln!("vlan_join: field {}: the play's Hit of the ticks through {k} handed to DME (the update numbered {})", ev.field(), k + 1);
                                l.sender.event(&net::record::Event::MsgOut { field: ev.field(), ty: 0, class: 64, to: -1, now: false, data }, &mut l.outs, &mut l.ins, t);
                            }
                        }
                        l.seal_applied = true;
                    }
                    if let net::record::Event::TimeNet { field, time } = ev {
                        // (lane n29) the connection closed in this update: its client leaves before the `time net`
                        if l.rx.leaves.contains(&field) {
                            let host_game = l.rx.rx.objects.get(&0).filter(|o| o.class == 4).map(|o| o.data.clone());
                            let evs = l.rx.leave();
                            // (lane n29) zDoClientLeavesCallback: the master left and this side is the new one --
                            // ftsNetworkGameInit makes its game object (CreateLocalGame, then UpdateLocalGame) in the
                            // next frame, after this update. Its bytes besides the winner are STAND-INS: the host's last
                            // game object (the CZNetGame this side mirrored); the record checks only the winner's field
                            // update (no connection: no datagram shows the rest)
                            let me = l.rx.rx.my_client;
                            if evs.iter().any(|e| matches!(e, net::recv::Event::Master { client } if Some(*client) == me)) {
                                l.takeover = host_game;
                            }
                            eprintln!("vlan_join: field {field}: the connection closed (rt_udp's 30 s silence): {evs:?}");
                        }
                        l.rx.rx.now = time;
                        // (lane n28) the remote SEAL as the next frame's tick sees it: this update's reads and net time
                        if let (Some(front), Some(sink)) = (l.seal.as_ref().and_then(|q| q.front().copied()), l.remote.as_mut()) {
                            let o = remote_seal(&l.rx.rx);
                            if front.is_some() || o.is_some() {
                                l.rx_tally[if o.is_some() { 4 } else { 5 }] += 1;
                                // (lane n35) the game object this update left, before the state that closes the number
                                if let (Some(gs), Some(g)) = (l.game_sink.as_mut(), l.rx.rx.objects.values().find(|o| o.class == 4)) {
                                    gs(front.map_or(0, |k| k + 1), g.data.clone());
                                }
                                // (lane n33) the update's Hits first: the frame that sees this state takes them
                                if let Some(hs) = l.hit_sink.as_mut() {
                                    let hits = std::mem::take(&mut l.hits_in);
                                    l.hits_handed += hits.len();
                                    hs(front.map_or(0, |k| k + 1), hits);
                                }
                                if let Some(bs) = l.blend_sink.as_mut() {
                                    bs(front.map_or(0, |k| k + 1), std::mem::take(&mut l.blends_in));
                                }
                                let fields = std::mem::take(&mut l.fields_in).into_iter().filter(|(i, _)| o.as_ref().is_some_and(|(at, _)| at == i)).map(|(_, f)| f).collect();
                                sink(front.map_or(0, |k| k + 1), o.map(|(_, d)| d), l.rx.rx.now, fields);
                            }
                        }
                    }
                    if matches!(ev, net::record::Event::TimeNet { .. }) {
                        if let Some(q) = l.seal.as_mut() {
                            q.pop_front();
                            l.phases.pop_front();
                        }
                        l.seal_applied = false;
                    }
                    // (lane n23) the record's reads past the front end: the receiving half takes the datagram the Sender reads
                    if matches!(ev, net::record::Event::Recv { n, .. } if n > 0) {
                        l.take_in();
                    }
                    // (lane n33) the record's Hits: the play's are sent instead (above)
                    let theirs = l.hit_src.is_some() && matches!(ev, net::record::Event::MsgOut { ty: 0, .. });
                    if !theirs {
                        l.sender.event(&ev, &mut l.outs, &mut l.ins, t);
                    }
                    // (lane n29) the update that closed the connection done: the new master's game object made, its winner
                    // the value the next frame begins with (the seal queue's front: that frame's tick)
                    if matches!(ev, net::record::Event::TimeNet { .. })
                        && let Some(mut data) = l.takeover.take()
                    {
                        let k = l.seal.as_ref().and_then(|q| q.front().copied()).flatten();
                        if let (Some(k), Some(src), Some(r)) = (k, l.game_src.as_mut(), net::recv::field_range(4, 9))
                            && let Some(g) = src(k)
                        {
                            data[r.start] = g.winner;
                        }
                        l.game_obj = l.sender.create_unconnected(4, b"GameObject", data);
                        eprintln!("vlan_join: field {}: the new session master's game object made: {:?}", ev.field(), l.game_obj);
                    }
                }
                l.at += 1;
            }
            // the menus' calls after the update they followed
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.menu).into_iter().partition(|(u, _)| *u < field);
            self.menu = later;
            for (_, s) in now {
                self.objects += hand(&mut l, &s);
            }
            for w in std::mem::take(l.sender.wire.as_mut().unwrap()) {
                let mut g = Dgram::from_line(&w.line).expect("an address");
                g.data = w.bytes;
                if generated_kind(&g).is_some() {
                    continue; // the lobby's: the front end's (below)
                }
                *l.how.entry(w.how).or_default() += 1;
                // (lane n23) this side's send: the session's keys, its own objects' creator (the receiving half's)
                match l.rx.session.decode(w.line.peer(), &g.data) {
                    Ok(d) => {
                        l.rx_tally[2] += 1;
                        if let net::rt::Body::Dme(recs) = &d.body {
                            l.rx.rx.sent(recs);
                        }
                    }
                    Err(e) => {
                        l.rx_tally[3] += 1;
                        if l.rx_fail.len() < 4 {
                            l.rx_fail.push(format!("out, field {}: {e:?}", w.line.field));
                        }
                    }
                }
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
            self.lead_one();
        }
    }

    /// (lane n31) One field as the port moves it: an answer still held first, then this field's list out, then the
    /// peer's for the same field in.
    fn lead_one(&mut self) {
        self.send_held();
        if self.port_done {
            return;
        }
        let f = self.next;
        self.held = Some(f);
        self.send_held();
        if self.port_done {
            return;
        }
        self.recv_one();
        if !self.port_done && self.held != Some(f) {
            panic!("vlan_join: the peer is at field {:?}, this side at {f}", self.held);
        }
        self.held = None;
    }

    fn make(&mut self, field: u32, data: Vec<u8>, dst: [u8; 4], what: &str) {
        if field <= self.sent_upto && self.held != Some(field) {
            self.late.push(format!("{what} for field {field} (sent through {})", self.sent_upto));
        }
        let d = Dgram { src: self.me, dst, sport: 3658, dport: 3658, data };
        self.lobby.push((field, d.clone()));
        self.made.entry(field).or_default().push(d);
    }
}

impl ui::replay::Live for Harness {
    fn reads(&mut self, i: usize, v: u64) {
        let _ = i;
        if let Some(d) = self.clock.as_mut() {
            d.frame(self.frame_field, v - self.visits);
        }
        self.visits = v;
    }

    fn before(&mut self, i: usize, frames: &[Frame]) -> Frame {
        let a = if i == 0 { frames[0].field.saturating_sub(2) } else { frames[i - 1].field };
        // (lane n15) this frame's updates: its start and, in a frame that spins fields inside one call (DME's blocking
        // connect), every field but its last (`ups`); RT reads each datagram at the first at or after its arrival.
        // Exchange through the field after the frame's start, or through the spin's last update (lane n12: one that
        // arrives at the frame's closing field is read by the next frame -- exchanging through it would send the field
        // after the frame's start before the frame ran, its update's object pass ahead of its callbacks)
        let b = frames[i].field;
        let mine: Vec<u32> = self.ups.iter().copied().filter(|u| (a..b).contains(u)).collect();
        let upto = mine.last().map_or(a + 1, |x| (*x).max(a + 1));
        // (lane n31) the frame that starts at `a` reads the arrivals through `a`; its sends reach the wire at `a + 1`,
        // exchanged by the next frame. A frame that spins fields inside one call (DME's blocking connect) reads each
        // spin update's arrivals: every field through the last is exchanged now, each list out before the peer's in, as
        // the port moves them (a field's list never waits on that field's arrivals; the menus send nothing inside a
        // spin). `upto` becomes what is received so far: a later arrival is owed to the next frame, never "never came".
        let spin = !mine.is_empty() && upto > a + 1;
        self.exchange_to(if spin { upto } else { a });
        let upto = self.next.saturating_sub(1).min(upto);
        let mut f = frames[i].clone();
        self.frame_field = f.field;
        let mut reads = vec![];
        let mut drop_at = vec![];
        // the last frame's owed datagrams first (arrival order), then this frame's; those past `upto` owed on
        let mut lines: Vec<(Option<usize>, String)> = std::mem::take(&mut self.owed).into_iter().map(|l| (None, l)).collect();
        lines.extend(f.net.iter().cloned().enumerate().map(|(k, l)| (Some(k), l)));
        for (k, l0) in lines {
            let w: Vec<&str> = l0.split(' ').collect();
            if w.len() == 5 && w[1] == "in" && w[0].parse::<u32>().unwrap_or(0) > upto {
                self.owed.push(l0.clone());
                continue;
            }
            let mut scratch = l0.clone();
            let l = match k {
                Some(k) => &mut f.net[k],
                None => &mut scratch,
            };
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
                        self.queue.push_back((field, d));
                    }
                    None => {
                        if self.diff_in.len() < 8 {
                            self.diff_in.push(format!("field {field}: the record's {l} never came"));
                        }
                    }
                }
            } else if let Some(r) = l.split(" call sceBInetRecvFrom(").nth(1) {
                // (lane n15) the record's read: the comparison (the frame's reads are made below)
                let n: usize = r.split("-> ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or(0);
                if n > 0 {
                    self.reads[3].push((w[0].parse::<u32>().unwrap_or(0), n));
                    if let Some(k) = k {
                        drop_at.push(k);
                    }
                }
            }
        }
        // (lane n15) RT's reads: the socket's queue at each of the frame's updates, each line before the frame's first
        // line (but the datagrams' and the spin's) at or after its update
        for &u in &mine {
            while self.queue.front().is_some_and(|q| q.0 <= u) {
                let (_, d) = self.queue.pop_front().unwrap();
                self.reads[2].push((u, d.data.len()));
                reads.push((u, d));
            }
        }
        let mut net = Vec::with_capacity(f.net.len() + reads.len());
        let mut r = reads.iter().peekable();
        for (k, l) in std::mem::take(&mut f.net).into_iter().enumerate() {
            if drop_at.contains(&k) {
                continue;
            }
            let w: Vec<&str> = l.splitn(3, ' ').collect();
            let lf: u32 = w[0].parse().unwrap_or(0);
            if !(w.len() > 1 && (w[1] == "in" || w[1] == "out" || l.ends_with(" spin field"))) {
                while let Some((u, d)) = r.next_if(|x| x.0 <= lf) {
                    net.push(format!("{u} call sceBInetRecvFrom(1450) -> {} from port {}", d.data.len(), d.sport));
                }
            }
            net.push(l);
        }
        for (u, d) in r {
            net.push(format!("{u} call sceBInetRecvFrom(1450) -> {} from port {}", d.data.len(), d.sport));
        }
        f.net = net;
        // DME's answer to a host's ServerResponse: the info request, out after the read
        for (field, d) in reads {
            // (lane n13) the host's DME answers a refresh while it hosts (RequestServersPacketHandler: its port and
            // address, to the asker), out after the read; an info request waits for the front end's game info
            if self.hosting && d.data.len() == 18 && d.data[12..14] == [0, 0x13] {
                let q = net::lobby::server_response(3658, self.me).expect("the answer");
                self.make(field + 1, q, d.src, "server response");
            }
            if d.data.len() == 22 && d.data[12..14] == [2, 0x1a] && self.me[3] == 1 {
                self.asked.push_back(field);
            }
            if d.data.len() == 22 && d.data[12..14] == [0, 0x14] {
                let port = i32::from_le_bytes(d.data[14..18].try_into().unwrap());
                let addr = i32::from_le_bytes(d.data[18..22].try_into().unwrap());
                let q = net::lobby::info_request(addr, port).expect("the info request");
                self.make(field + 1, q, d.src, "info request");
            }
        }
        f
    }

    fn after(&mut self, i: usize, frames: &[Frame], sent: &[ui::lan::LanSend], in_update: usize) {
        let a = if i == 0 { frames[0].field.saturating_sub(2) } else { frames[i - 1].field };
        for (k, s) in sent.iter().enumerate() {
            if *s == ui::lan::LanSend::Refresh {
                self.make(a + 1, net::lobby::refresh().expect("the refresh"), [10, 0, 0, 255], "refresh");
            }
            if *s == ui::lan::LanSend::Host {
                self.hosting = true;
            }
            // (lane n13) the host's game info: cbLANInfoRequest's answer to the request read (func_0030CA80), out
            // after the read; the string pool past the name's NUL the record's
            if let ui::lan::LanSend::GameInfo(g) = s {
                let mut b = net::lobby::game_info((**g).clone()).expect("the game info");
                if let Some(p) = self.pool.pop_front() {
                    let nul = b[NAME_AT..NAME_AT + 64].iter().position(|&c| c == 0).unwrap_or(64);
                    b[NAME_AT + nul..NAME_AT + 64].copy_from_slice(&p[nul..64]);
                }
                let at = self.asked.pop_front().map_or(a + 1, |f| f + 1);
                self.make(at, b, [10, 0, 0, 2], "game info");
            }
            // (lane n12) an update's callbacks' calls reach DME now (this update's events run after this frame); the
            // menus' after the update's
            if k < in_update {
                if let Some(l) = self.send.as_mut() {
                    self.objects += hand(l, s);
                }
            } else {
                let last = frames[i].field.saturating_sub(1).max(a);
                if last < self.sent_upto {
                    self.late.push(format!("the menus' {s:?} of frame {i} (its last field {last}, sent through {})", self.sent_upto));
                }
                self.menu.push((last, s.clone()));
            }
        }
    }
}

/// (MODE dme) What the front end handed the network, to the send side: 1 for an object made.
fn hand(l: &mut Live, s: &ui::lan::LanSend) -> usize {
    match s {
        // (lane n11) CreateLocalPersona's objects from the Rust front end: DME sends them whole (the persona's m_c is
        // the blather's index, DME's next free after the persona's). (lane n12) The blather's too: its ten UI
        // variables (MPLOCALSOP1-5, MPTAUNTMSG1-5) are dlgNetLogin's SOP and TAUNT texts' PERSISTENT UIVARs, made
        // at that design's load (each LoadSpec's GetUIVar).
        ui::lan::LanSend::Objects { persona, blather } => {
            let mut persona = persona.clone();
            // (lane n13) on the host ftsNetworkGameInit's game object took index 0 first (its block starts at 0); its
            // bytes are the record's, so the send side makes it only at its first full update: the persona is 1
            let next = l.sender.client.as_ref().map_or(0, |c| c.next_index()).max(l.host as u16);
            persona[0xc..0xe].copy_from_slice(&(next + 1).to_le_bytes());
            // (lane n13) the call's net time is the update's before it (the host makes them long before their first
            // full update: CreateLocalPersona at dlgGameLobby's entry, sent when the joiner joins)
            let at = Some(l.sender.net_time() as i32);
            l.sender.objects.push((1, b"PersonaObject".to_vec(), persona, at));
            l.sender.objects.push((2, b"BlatherObject".to_vec(), blather.clone(), at));
            2
        }
        ui::lan::LanSend::Persona(p) => {
            let mut p = p.clone();
            let c = l.sender.client.as_ref();
            let blather = c
                .and_then(|c| c.object(2, b"BlatherObject"))
                .map_or(c.map_or(0, |c| c.next_index()).max(l.host as u16) + 1, |o| o.index);
            p[0xc..0xe].copy_from_slice(&blather.to_le_bytes());
            l.sender.set_object(1, b"PersonaObject", &p);
            0
        }
        _ => 0,
    }
}

fn main() {
    run(std::env::args().collect(), None, None, None, None, None, None, None, None);
}

/// (lane n23) The harness: `a` its arguments (`DIR RECORD [lobby|dme] [CENSUS]`), `stream` the play's own SEAL ticked by
/// the caller (the object after each tick, by tick index; blocking until made) -- else VLAN_SEAL's.
pub fn run(a: Vec<String>, mut stream: Option<SealSrc>, remote: Option<RemoteSink>, game_src: Option<GameSrc>, hit_src: Option<HitSrc>, hit_sink: Option<HitSink>, game_sink: Option<GameSink>, blend_sink: Option<BlendSink>, pause_src: Option<PauseSrc>) {
    let (dir, rec) = (&a[1], &a[2]);
    let dme = a.get(3).is_some_and(|m| m == "dme");
    let log = String::from_utf8_lossy(&gamez::runlog::read(rec).expect("the peer's record")).into_owned();
    // (lane n13) the record's instance: 0 (the host, 10.0.0.1) listens and the port's instance 1 connects
    let host = log.lines().any(|l| l.starts_with("[net] lan: instance 0 "));
    // (lane n11) the persona's field updates DME's pass over the Rust front end's bytes, not the record's `field out`
    // lines (which become the comparison); (lane n12) the default in `dme`, the harness's order inside an update
    // being the game's (the update's callbacks, then its object pass)
    // (lane n13) not yet on the host: its persona's field update at 9576 came one update early. (lane n14) DME's pass
    // goes by object index: the host's persona (1) after its game object's (0, the record's), not before
    let own = dme;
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
        let read = |va: u32, n: usize| ovl.zsealetc.at(va, n).map(|s| s.to_vec());
        (net::crypt::KeyPair::software(read), net::lint::Tables::read(read))
    };
    let (key, tables) = key;
    let send = dme.then(|| {
        let events: Vec<net::record::Event> = log.lines().filter_map(net::record::event).collect();
        let outs = events
            .iter()
            .filter_map(|e| if let net::record::Event::Datagram(l) = e { (l.dir == net::record::Dir::Out).then(|| l.clone()) } else { None })
            .collect();
        let mut sender = net::send::Sender::new(key.clone().expect("the software key"));
        sender.wire = Some(vec![]);
        sender.own_fields = own;
        // (lane n17) the boot's RSA key pair (LargeInt.c's search over the boot's draws: the platform's seed word,
        // the RTC's midnight): the ClientConnects' key made, not the record's
        sender.rsa_public = tables.as_ref().map(|t| net::lint::boot_pair(t, (1_068_508_800u64 % 86_400) as u32, 0x9E37_79B9u32.wrapping_mul(if host { 1 } else { 2 })).0);
        let resend = a.get(4).map(|_| ui::netclock::Resend::new(&events));
        // (lane n21) VLAN_SEAL=trace: the play's own SEAL from the record's own trace (lan::local::TraceFeed);
        // VLAN_SEAL=PATH: the play's own SEAL from Rust's (the viewer's PADREC_FEED: `tick hex` lines, the SealState
        // after each tick on the record's pad) -- each update takes the tick whose `b` line came last before it
        // (lane n23) the stream (the SEAL ticked in this process) or VLAN_SEAL: each update takes the tick whose `b` line
        // came last before it; `trace` the record's own object at each update
        let how = std::env::var("VLAN_SEAL").ok();
        let mut seal_src: Option<SealSrc> = None;
        let mut phases = VecDeque::new();
        let seal = (stream.is_some() || how.is_some()).then(|| {
            let mut feed = lan::local::TraceFeed::new(log.contains("\n[sim] Wf "));
            let mut ticks = 0usize;
            let mut phase = 0u8;
            let mut q = VecDeque::new();
            let mut traced: Vec<Option<Vec<u8>>> = vec![];
            let trace = stream.is_none() && how.as_deref() == Some("trace");
            for line in log.lines() {
                if line.starts_with("[sim] b pos ") {
                    ticks += 1;
                    phase = 0;
                }
                // (lane n35) the pause between rounds: the master's ReplayMission, or the client's major state 5 received;
                // then CMPExitState::Tick's respawn (ResetAmmo's first `Wk` line)
                // (lane n36) first CMPExitState::Init, its menu's load (the stats sent by the update after it)
                if line.starts_with("[ui] screen dlgMultiplayerRound.rdr") {
                    phase = phase.max(1);
                } else if line.contains(" UI ReplayMission(") || (line.starts_with("[net] ") && line.contains(" state major 5 ")) {
                    phase = phase.max(2);
                } else if phase == 2 && line.starts_with("[sim] Wk ") {
                    phase = 3;
                }
                feed.line(line);
                if matches!(net::record::event(line), Some(net::record::Event::TimeNet { .. })) {
                    phases.push_back(phase);
                    if trace {
                        q.push_back(Some(traced.len()));
                        traced.push(feed.ready().then(|| feed.obj.clone()));
                    } else {
                        q.push_back(ticks.checked_sub(1));
                    }
                }
            }
            seal_src = Some(match (stream.take(), how) {
                (Some(st), _) => st,
                (None, Some(h)) if h == "trace" => Box::new(move |k: usize| traced.get(k).cloned().flatten()),
                (None, Some(path)) => {
                    let rust: Vec<Vec<u8>> = std::fs::read_to_string(&path)
                        .expect("VLAN_SEAL's feed")
                        .lines()
                        .filter_map(|l| l.split_once(' ').map(|(_, h)| (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()))
                        .collect();
                    Box::new(move |k: usize| rust.get(k).cloned())
                }
                (None, None) => unreachable!(),
            });
            sender.own_class = Some(0);
            // (lane n22) a played round: the record's bytes never sent
            sender.play = true;
            q
        });
        // (lane n29) the receiving half's leaves: rt_udp's silence over the record's own clock (the update whose tick
        // closes the connection: NetClientLeaves there)
        let mut rx = net::recv::Feed::new(key.clone().expect("the software key"));
        rx.leaves = ui::netclock::silence(&log, key.as_ref()).map(|s| s.leaves()).unwrap_or_default();
        Live { sender, events: net::send::timed(&events), at: 0, outs, ins: VecDeque::new(), how: BTreeMap::new(), host, resend, seal, seal_src, seal_applied: false, game_src, game_sink, hit_src, hits_sent: 0, hits_in: vec![], hit_sink, hits_handed: 0, blends_in: vec![], blend_sink, phases, pause_src, pause: None, game_obj: None, takeover: None, rx, remote, fields_in: vec![], rx_tally: [0; 6], rx_fail: vec![] }
    });
    let path = format!("{dir}/lan.sock");
    // (lane n31) the record's last field (its run's `[pad] quit`): a leader leaves there, as the port's run did -- with no
    // port on the other side nothing else ends the exchange (two leaders went on past field 100,000,000)
    let end_field: u32 = log
        .lines()
        .filter_map(|l| l.strip_prefix("[clock] ").or_else(|| l.strip_prefix("[net] ")))
        .filter_map(|l| l.split(' ').next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(u32::MAX);
    let me = if host { [10, 0, 0, 1] } else { [10, 0, 0, 2] };
    let pool: VecDeque<Vec<u8>> = want
        .values()
        .flatten()
        .filter(|d| generated_kind(d) == Some("game info"))
        .map(|d| d.data[NAME_AT..NAME_AT + 64].to_vec())
        .collect();
    let sock = if host {
        let _ = std::fs::remove_file(&path);
        let l = std::os::unix::net::UnixListener::bind(&path).expect("listen on DIR/lan.sock");
        eprintln!("vlan_join: the host (instance 0) waiting for the port's instance 1 on {path}");
        l.accept().expect("the port's instance 1").0
    } else {
        (0..1200)
            .find_map(|_| {
                UnixStream::connect(&path).ok().or_else(|| {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    None
                })
            })
            .expect("instance 0 never listened")
    };
    let want_all = want.clone();
    let mut h = Harness {
        peer: Peer { sock },
        me,
        hosting: false,
        asked: VecDeque::new(),
        pool,
        send,
        replayed,
        want,
        made: BTreeMap::new(),
        lobby: vec![],
        live: BTreeMap::new(),
        queue: VecDeque::new(),
        next: 1,
        held: None,
        sent_upto: 0,
        port_done: false,
        got: 0,
        same_in: 0,
        diff_in: vec![],
        sent: 0,
        late: vec![],
        objects: 0,
        owed: vec![],
        menu: vec![],
        own_until: u32::MAX,
        clock: a.get(4).map(|c| {
            let mut d = ui::netclock::Driver::keyed(&log, &std::fs::read_to_string(c).expect("the census"), key.as_ref()).expect("a clock record (PLAT_NET_CLOCK=2)");
            // the instance's platform seed word (z_ee_seed_word) and the RTC's time of day (lan_record.sh's
            // PLAT_CLOCK 1068508800: midnight)
            d.seed_word = 0x9E37_79B9u32.wrapping_mul(if host { 1 } else { 2 });
            d.tod = (1_068_508_800u64 % 86_400) as u32;
            // (lane n15) the update's read counts the harness's through the front end
            d.reads_through = frames.last().map_or(0, |f| f.field);
            d
        }),
        ups: {
            let mut u: Vec<u32> = frames.iter().map(|f| f.field).collect();
            for w in frames.windows(2) {
                if w[1].field > w[0].field + 2 {
                    u.extend(w[0].field + 1..=w[1].field - 2);
                }
            }
            u.sort_unstable();
            u.dedup();
            u
        },
        sread_at: 0,
        reads: Default::default(),
        visits: 0,
        frame_field: 0,
        times: [0; 4],
        times_differ: vec![],
    };
    let r = ui::replay::run_live(fe, &frames, "dlgIntroScreen.rdr", usize::MAX, false, key, Some(&mut h)).expect("the boot screen");
    eprintln!("vlan_join: the front end {} of {} frames held, refused {:?}", r.frames_same, r.frames, r.refused);
    h.own_until = frames.last().map_or(0, |f| f.field);
    // past the front end's record: the record's datagrams (and anything made but not yet sent)
    // (lane n31) to the record's last field, then leave as the record's run did
    loop {
        if h.next > end_field {
            eprintln!("vlan_join: the record's run ends at field {end_field}: this side leaves the virtual LAN");
            let _ = h.peer.sock.shutdown(std::net::Shutdown::Both);
            h.port_done = true;
            break;
        }
        h.lead_one();
        if h.port_done {
            break;
        }
    }
    // (lane n29) the port gone (its run over: the peer left) and a remote SEAL handed to the viewer: the record's
    // updates run on with nothing coming in -- the silence rt_udp hears, the leave at its update (`Feed::leaves`), the
    // sink told the object is gone
    if h.send.as_ref().is_some_and(|l| l.remote.is_some()) {
        let at = h.next;
        h.run_sender(u32::MAX);
        eprintln!("vlan_join: the port gone at field {at}: the record's updates run on to its end, nothing in");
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
        if let Some(rs) = &l.resend {
            eprintln!(
                "vlan_join: RT's flush from the model: the record's {} connected sends dropped, {} placed; {} sent, {} reaching the wire at the record's field",
                rs.dropped, rs.placed, r.flush.0, r.flush.1
            );
            for x in &r.flush_differ {
                eprintln!("  flush differs: {x}");
            }
        }
        let objs: Vec<String> = l.rx.rx.objects.iter().map(|(i, o)| format!("{i}: class {} owner {}", o.class, o.owner)).collect();
        eprintln!(
            "vlan_join: the receiving half: in {} taken / {} not, out {} / {}; my client {:?}; objects {objs:?}; the remote SEAL handed {} times, absent {}; {:?}",
            l.rx_tally[0], l.rx_tally[1], l.rx_tally[2], l.rx_tally[3], l.rx.rx.my_client, l.rx_tally[4], l.rx_tally[5], l.rx_fail
        );
        if l.hit_src.is_some() {
            eprintln!("vlan_join: the play's Hits sent {} (the record's own dropped); the port's handed to the play {}", l.hits_sent, l.hits_handed);
        }
        for p in &l.rx.problems {
            eprintln!("  the receiving half: {p}");
        }
        // VLAN_ALL_DIVERGED=1: every one (a report's length, not a behaviour)
        for d in l.sender.report.divergences.iter().take(if std::env::var("VLAN_ALL_DIVERGED").is_ok() { usize::MAX } else { 3 }) {
            eprintln!("  send side DIVERGED: {d}");
        }
    }
    if h.clock.is_some() {
        let [m, t, d, r] = h.times;
        eprintln!("vlan_join: time net from net::census: {m} made, {t} taken (reads the record's), {d} set by DME (the record's), {r} past the front end (the record's); {} differ from the record's", h.times_differ.len());
        for x in &h.times_differ {
            eprintln!("  time net differs: {x}");
        }
        if let Some(d) = &h.clock {
            eprintln!("  taken updates by source: {:?}", d.why);
        }
    }
    // (lane n15) RT's reads through the front end, made by the rule, against the record's
    for (who, m, r) in [("the send side", &h.reads[0], &h.reads[1]), ("the front end", &h.reads[2], &h.reads[3])] {
        let same = m.iter().zip(r.iter()).take_while(|(x, y)| x == y).count();
        eprintln!("vlan_join: RT's reads ({who}) made by the rule {}, the record's {}: {same} equal (field, bytes) in order", m.len(), r.len());
        if let (Some(x), Some(y)) = (m.get(same), r.get(same)) {
            eprintln!("  first differs: made {x:?}, the record's {y:?}");
        }
    }
    if let Some(d) = &h.clock {
        for x in &d.reads_differ {
            eprintln!("  census reads differ: {x}");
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
    // (lane n32) and as netcmp holds them: the bytes the sender never wrote masked (a lobby datagram is unsealed:
    // decoded with no key). The port's game info carries its heap past the string pool's NUL.
    let masked = |d: &Dgram| {
        let src = format!("{}.{}.{}.{}:{}", d.src[0], d.src[1], d.src[2], d.src[3], d.sport);
        let mut s = net::rt::Session::new(net::crypt::KeyPair { modulus: [0; 64], private: [0; 64] });
        s.decode(&src, &d.data).ok().map(|x| x.masked())
    };
    let alike = |x: &(u32, Dgram), y: &(u32, Dgram)| {
        x == y || (x.0 == y.0 && Dgram { data: vec![], ..x.1.clone() } == Dgram { data: vec![], ..y.1.clone() } && masked(&x.1).is_some() && masked(&x.1) == masked(&y.1))
    };
    let same = mine.iter().zip(&port).take_while(|(x, y)| x == y).count();
    let alike_n = mine.iter().zip(&port).take_while(|(x, y)| alike(x, y)).count();
    eprintln!("vlan_join: generated {} lobby datagrams, the record's {}: {same} equal (field, addresses, bytes) in order, {alike_n} with the never-written bytes masked", mine.len(), port.len());
    for (x, y) in mine.iter().zip(&port).skip(alike_n).take(1) {
        eprintln!("  first differs: made {} {:?} {}, record {} {:?} {}", x.0, generated_kind(&x.1), hexs(&x.1.data), y.0, generated_kind(&y.1), hexs(&y.1.data));
    }
}
