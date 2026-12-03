//! (lane n16) A connected update's clock reads as state: rt_udp's connection (rt_udp.c) as far as the clock sees it,
//! driven update by update by [`crate::census::Census::update_conn`].
//!
//! A DME update on a connection in state 12 reads RT's clock, beyond a lobby update's, in these places (read from
//! the decomp; the census of lane n13's clock pair -- `PLAT_NET_CLOCK=2`, n7's quiet pads -- agrees read for read):
//! - **the receive** (the voice library's endpoint polls the shared channel first, `func_0061BC68` ->
//!   `func_00643878`): each datagram one `rt_comm_metric_add_data` read; a connection's data stamps `tLastRecv`
//!   (`func_00641490`) and, reliable, queues its ack (`func_00641B08` -> `func_0063FA28`: a message of its own, type
//!   0x20, no flush); an ack (`func_00641308`) measures the round trip when it acks the awaited sequence
//!   (`func_00641D50`: `rt_time_elapsed(tSent)`, then srtt/rttvar/rto) and, when it finds the datagram in the ring,
//!   drops it and stamps `tLastRecv`.
//! - **rt_p2p's tick** (`func_0063A5C0` -> `func_0063F4C8` -> `func_0063F3A8`): the flush ([`Census::flush`]), the
//!   state-12 checks, then rt_p2p's poll (`func_0063B708`) hands each message to DME, whose answers (a ping
//!   request's, `func_0061E300`) are queued at once (`func_0063E928`: the payload placed, then the flush).
//! - **after tNow** (`func_0061BEE8`): the pings every 3 s of net time (`func_006192A0`: its `nSent` a local read,
//!   then `NetSendMessage`), the object pass's field updates (`func_0061A488`, each a `func_0063E928`), and an
//!   answered ping's callback (`func_00619138`: two local reads and its stamp).
//!
//! The flush (`func_006400A8`) reads `tLastSend`'s age, and stops unless more than `x3C` (30) ms of RT's clock have
//! passed or a bit-0 datagram waits (`nReliable`); then each message in ring order: a sent reliable one reads its
//! retransmit age (resent when `nRto * sends` is less), an unsent one goes -- `rt_comm_send_to`'s metric read, the
//! awaited sequence's `rt_time_start(tSent)` (an unreliable one's sequence is 0, so with nothing awaited it starts
//! `tSent` too), a reliable one's `rt_time_start` of its send stamp, and `tLastSend`'s stamp.
use crate::census::{Census, elapsed_ms};

/// The flush gate: `pUdp->x3C` (`func_0063DD18`'s default, rt_udp.c:375).
pub const FLUSH_MS: u32 = 30;
/// The largest payload a queued datagram grows to: `pUdp->nMaxPacket`, (lane n18) 512 -- DME's `func_00616C98` opens rt_p2p
/// with `field_08 = 512`, which rt_p2p hands rt_udp as `nMaxPacket` (rt_udp.c:373's 1438 is only the default for 0).
/// The joiner's 7803 (144 + 498 bytes) goes as two datagrams by it; no datagram of the records is longer than 525.
pub const MAX_PACKET: usize = 512;

/// One message in a connection's send ring.
#[derive(Clone, Debug, PartialEq)]
pub struct RtMsg {
    /// RT's type (the header's flags without 0x80: 0x40 data, 0x20 ack, 4 reliable, 2 sequenced, 1 flush now).
    pub ty: u8,
    pub seq: u32,
    pub len: usize,
    /// `sent.nType`: 0 not yet sent, else 2 + the resends (a reliable one, kept until acked).
    pub sends: u32,
    /// Its last send's stamp.
    pub stamp: (u32, u32),
}

/// rt_udp's connection, its clock-facing state.
#[derive(Clone, Debug, PartialEq)]
pub struct RtConn {
    pub ring: Vec<RtMsg>,
    pub last_send: (u32, u32),
    pub sent_at: (u32, u32),
    pub await_seq: u32,
    pub srtt: u32,
    pub rttvar: u32,
    pub rto: u32,
    /// `nReliable`: bit-0 messages queued and not yet sent.
    pub reliable: u32,
    /// The next reliable sequence (`func_0063F948`).
    pub next_seq: u32,
    /// (lane n19) `nState` as far as the clock sees it: 12 connected; 9 the accepting end before its key is acked
    /// (`func_00640EA0`) -- `func_0063F3A8`'s keep-alive check (state 12) does not run and `func_0063F4C8` reads
    /// `tLastRecv` once; 11 when the key's ack is read (`func_00641308`), which the tick's switch makes 12 with no read.
    /// (lane n29) 2 silent past [`SILENCE_MS`] (closed at the next tick: event 6, rt_p2p's leave), 4 closed (freed
    /// [`FREE_MS`] after its last input), 0 freed (no reads at all).
    pub state: u8,
    /// (lane n29) `tLastRecv`'s stamp: a connection's data (`func_00641490`) and an ack that finds its datagram.
    pub last_recv: (u32, u32),
}

/// (lane n29) rt_udp's silence (`func_0063F4C8`, rt_udp.c:1150): a state-12 (or 5, 8, 9) connection whose `tLastRecv`
/// is more than this old is made state 2, which the NEXT tick's switch closes (event 6). The joiner of ctc4/1 last
/// hears the host at 15061 (the 22-byte datagram at 15067 is unconnected: its id word 0): 30,021 ms at 16855's switch
/// (29,988 at 16853's), the leave in 16856's update.
pub const SILENCE_MS: u32 = 30_000;
/// (lane n29) A closed connection (state 4) is freed (zeroed, state 0) once its `tLastRecv` is more than this old.
pub const FREE_MS: u32 = 10_000;

/// (lane n29) What rt_udp's switch did to the connection in one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// Nothing (or 11 made 12).
    Kept,
    /// Silent past [`SILENCE_MS`]: state 2.
    Silent,
    /// Event 6 (state 2's tick): rt_p2p closes it (`func_0063B0B8` -> `func_0063C170`: `pfnLeave(index, 1)`, then
    /// `func_0063E830`, which makes a connection not in 12 or 3 state 4) -- DME's `func_0061D7A8` event 1: the peer left.
    Closed,
    /// State 4 past [`FREE_MS`]: zeroed.
    Freed,
}

impl RtConn {
    /// (lane n29) `func_0063F3A8`'s keep-alive check reads the clock (state 12 only).
    pub fn keepalive_reads(&self) -> bool {
        self.state == 12
    }

    /// (lane n29) `func_0063F4C8`'s switch reads `tLastRecv`'s age in this state (4, 5, 8, 9, 12).
    pub fn switch_reads(&self) -> bool {
        matches!(self.state, 4 | 5 | 8 | 9 | 12)
    }

    /// (lane n29) `func_0063F4C8`'s switch for the connection; `now` its read's stamp where [`RtConn::switch_reads`].
    pub fn switch(&mut self, now: Option<(u32, u32)>) -> Switch {
        let silent = |c: &RtConn, ms: u32| now.is_some_and(|t| elapsed_ms(c.last_recv, t) > ms);
        match self.state {
            5 | 8 | 9 | 12 if silent(self, SILENCE_MS) => {
                self.state = 2;
                Switch::Silent
            }
            11 => {
                self.state = 12;
                Switch::Kept
            }
            2 => {
                // case 2: the send buffer emptied (`func_006314C0`), event 6
                self.ring.clear();
                self.reliable = 0;
                self.await_seq = 0;
                self.state = 4;
                Switch::Closed
            }
            4 if silent(self, FREE_MS) => {
                *self = RtConn { state: 0, rto: 0, ..RtConn::default() };
                Switch::Freed
            }
            _ => Switch::Kept,
        }
    }
}

impl Default for RtConn {
    fn default() -> Self {
        RtConn { ring: Vec::new(), last_send: (0, 0), sent_at: (0, 0), await_seq: 0, srtt: 0, rttvar: 0, rto: 1000, reliable: 0, next_seq: 0, state: 12, last_recv: (0, 0) }
    }
}

/// A datagram RT read in an update's receive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rd {
    /// The LAN lobby's (unconnected).
    Lobby,
    /// The voice library's (unconnected).
    Voice,
    /// A connection's data: its header's flags and the datagram's length (DME's ping: flags 0xC1, 26 bytes -- a
    /// request when none of ours is outstanding, else the answer).
    Data { flags: u8, len: usize },
    /// A connection's ack (its payload sealed: it acks the oldest reliable datagram sent and not yet acked -- RT's
    /// sequence goes in order on one connection).
    Ack,
}

/// What one connected update did that reads RT's clock, in the game's order where it matters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnUpdate {
    pub reads: Vec<Rd>,
    /// Unconnected sends inside the update (the voice library's): a metric read each.
    pub unc_sends: u32,
    /// The object pass's and the application's payloads after tNow (`func_0063E928`: type, length).
    pub post: Vec<(u8, usize)>,
    /// DME's own records queued at rt_p2p's poll (its answers: type, length).
    pub dispatch: Vec<Disp>,
    /// (lane n18) The application messages zNetFlushMessages queues at zNetUpdate's start, before NetUpdate's L1
    /// (RT's type, the payload's length).
    pub start: Vec<(u8, usize)>,
    /// DME's pings this update besides the ones the caller's 3 s rule answers (`update_conn`'s `pings`, given the
    /// local time at tNow).
    pub pings: u32,
}

/// (lane n18) One of DME's own records queued at rt_p2p's poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disp {
    /// RT's type and the payload's length.
    pub ty: u8,
    pub len: usize,
    /// The update's reads handed to DME before it (its trigger the last of them; the poll hands DME the messages in
    /// read order, a ping request answered at its own): `reads.len()` after them all.
    pub after: usize,
    /// DME's ping requests sent right after it (`func_0061FE18`, the master's NewClient: JoinAccept, the delay value,
    /// then `func_006192A0` three times -- each the message queued, then `nSent`'s local read).
    pub pings: u32,
}

/// One datagram the model sent: its type, sequence, and whether before tNow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub ty: u8,
    pub seq: u32,
    pub pre: bool,
    pub ns: i64,
    /// (lane n17) After tNow: the object pass's payloads queued when it went (the one whose queueing flushed it
    /// counted; 0 before the first -- a ping's, or before tNow).
    pub post: u32,
    /// (lane n18) Sent at zNetUpdate's start (zNetFlushMessages' queueing), before NetUpdate.
    pub start: bool,
}

impl Census {
    /// `func_006400A8` on the connection: answers the datagrams sent.
    pub fn flush(&mut self, pre: bool, out: &mut Vec<Sent>) {
        // (lane n29) a freed connection (state 0) returns before the gate's read
        if self.conn_rt.as_ref().is_some_and(|c| c.state == 0) {
            return;
        }
        let now = self.rt_read();
        let Some(c) = self.conn_rt.as_ref() else { return };
        if FLUSH_MS >= elapsed_ms(c.last_send, now) && c.reliable == 0 {
            return;
        }
        let mut i = 0;
        while i < self.conn_rt.as_ref().unwrap().ring.len() {
            let m = self.conn_rt.as_ref().unwrap().ring[i].clone();
            let mut expired = false;
            if m.sends != 0 {
                let t = self.rt_read();
                let c = self.conn_rt.as_ref().unwrap();
                expired = c.rto.wrapping_mul(m.sends) < elapsed_ms(m.stamp, t);
                if !expired {
                    i += 1;
                    continue;
                }
            }
            // the send: rt_comm_send_to's metric read
            self.metric_add();
            out.push(Sent { ty: m.ty, seq: m.seq, pre, ns: self.ns, post: 0, start: false });
            let mut keep = false;
            if m.seq == self.conn_rt.as_ref().unwrap().await_seq {
                if expired {
                    self.conn_rt.as_mut().unwrap().await_seq = 0;
                } else {
                    let t = self.rt_read();
                    self.conn_rt.as_mut().unwrap().sent_at = t;
                }
            }
            if m.ty & 4 != 0 {
                let t = self.rt_read();
                let c = self.conn_rt.as_mut().unwrap();
                c.ring[i].stamp = t;
                c.ring[i].sends = if m.sends == 0 { 2 } else { m.sends + 1 };
                keep = true;
            }
            if !expired && m.ty & 1 != 0 {
                let c = self.conn_rt.as_mut().unwrap();
                c.reliable = c.reliable.saturating_sub(1);
            }
            let t = self.rt_read();
            let c = self.conn_rt.as_mut().unwrap();
            c.last_send = t;
            if keep {
                i += 1;
            } else {
                c.ring.remove(i);
            }
        }
    }

    /// `func_0063E928`: a payload placed (appended to an unsent message of its kind with room, else a message of its
    /// own), then the flush.
    pub fn queue(&mut self, ty: u8, len: usize, pre: bool, out: &mut Vec<Sent>) {
        let Some(c) = self.conn_rt.as_mut() else { return };
        let ty = ty | 0x40;
        let mut found = None;
        if ty & 1 == 0 {
            for (i, m) in c.ring.iter().enumerate() {
                if m.sends != 0 {
                    continue;
                }
                if found.is_some() && ty & 2 != 0 && m.ty & 2 != 0 {
                    found = None;
                }
                if m.ty & 7 == ty & 7 && found.is_none() && m.len + len <= MAX_PACKET {
                    found = Some(i);
                }
            }
        }
        if let Some(i) = found {
            c.ring[i].len += len;
        } else {
            let seq = if ty & 4 != 0 {
                let s = c.next_seq;
                c.next_seq = c.next_seq.wrapping_add(1).max(1);
                s
            } else {
                0
            };
            c.ring.push(RtMsg { ty, seq, len, sends: 0, stamp: (0, 0) });
            if ty & 1 != 0 {
                c.reliable += 1;
            }
            if c.await_seq == 0 && ty & 4 != 0 {
                c.await_seq = seq;
            }
        }
        self.flush(pre, out);
    }

    /// `rt_comm_metric_add_data` (a datagram read or sent): its elapsed read.
    fn metric_add(&mut self) {
        self.metric();
    }

    /// One datagram RT read on the connection (after its metric read).
    fn conn_read(&mut self, r: Rd) {
        match r {
            Rd::Data { flags, len } => {
                // the key exchange's (80 bytes) goes to `func_00640940`, which stamps nothing; the rest `func_00641490`
                if len != 80 {
                    let t = self.rt_read(); // tLastRecv
                    if let Some(c) = self.conn_rt.as_mut() {
                        c.last_recv = t;
                    }
                }
                if flags & 0x40 != 0 && flags & 4 != 0
                    && let Some(c) = self.conn_rt.as_mut()
                {
                    c.ring.push(RtMsg { ty: 0x20, seq: 0, len: 5, sends: 0, stamp: (0, 0) });
                }
            }
            Rd::Ack => {
                let Some(c) = self.conn_rt.as_ref() else { return };
                let Some(m) = c.ring.iter().find(|m| m.sends != 0) else { return };
                let (ty, seq) = (m.ty, m.seq);
                if ((ty & 6) == 6 || ty & 4 != 0) && c.await_seq != 0 && seq == c.await_seq {
                    let t = self.rt_read();
                    let c = self.conn_rt.as_mut().unwrap();
                    let e = elapsed_ms(c.sent_at, t);
                    let (srtt, rttvar) = if c.srtt == 0 {
                        (e, e >> 1)
                    } else {
                        ((c.srtt * 7 + e) >> 3, (c.rttvar * 3 + (c.srtt as i32 - e as i32).unsigned_abs()) >> 2)
                    };
                    c.srtt = srtt;
                    c.rttvar = rttvar;
                    c.await_seq = 0;
                    c.rto = (srtt + rttvar.max(1)).min(500);
                }
                let c = self.conn_rt.as_mut().unwrap();
                if let Some(i) = c.ring.iter().position(|m| m.sends != 0 && m.ty == ty && m.seq == seq) {
                    if c.ring[i].len == 64 && c.ring[i].ty == 0x44 && c.state != 12 {
                        c.state = 11;
                    }
                    c.ring.remove(i);
                    let t = self.rt_read(); // tLastRecv
                    self.conn_rt.as_mut().unwrap().last_recv = t;
                }
            }
            _ => {}
        }
    }

    /// (lane n16) One connected update from the model: the frame(s) since the last update, then the update's receive,
    /// rt_p2p's tick and DME's answers up to tNow, then (after tNow) the pings, the object pass and the answered
    /// pings' callbacks -- L3, L4 and NetGetTime's last. `b`'s `reads`/`replies`/`voice_reads`/`sends` are as
    /// [`Census::update`]'s (the connection's datagrams NOT in `reads`); `pings` DME's ping requests this update.
    /// Answers the step and the datagrams the flushes sent.
    pub fn update_conn(&mut self, b: &crate::census::Between, u: &ConnUpdate, pings: &mut dyn FnMut(u32) -> u32) -> (crate::census::Step, Vec<Sent>) {
        let mut out = Vec::new();
        // DME's pings: a request answered at once (rt_p2p's poll), an answer's callback after tNow
        let mut ping = Vec::new();
        for r in &u.reads {
            ping.push(match r {
                Rd::Data { flags: 0xC1, len: 26 } if self.ping_out > 0 => {
                    self.ping_out -= 1;
                    Some(false)
                }
                Rd::Data { flags: 0xC1, len: 26 } => Some(true),
                _ => None,
            });
        }
        for _ in 0..b.sends {
            self.metric();
        }
        self.timer(2 * b.tasks + 2 * b.frames);
        self.ns += b.vsyncs as i64 * crate::clock::FIELD_NS;
        // (lane n18) zNetUpdate first sends the queued application messages (each func_0063E928: placed, then the flush)
        for (ty, len) in &u.start {
            self.queue(*ty, *len, true, &mut out);
        }
        for s in &mut out {
            s.start = true;
        }
        // L1, then the voice library's poll of the shared channel: every datagram's metric read and RT's handling
        self.rt_read();
        for r in &u.reads {
            self.metric();
            match r {
                Rd::Voice => {
                    self.timer(2);
                    self.rt_read();
                }
                Rd::Lobby => {}
                _ => self.conn_read(*r),
            }
        }
        for _ in 0..b.replies {
            self.metric();
        }
        for _ in 0..u.unc_sends {
            self.metric();
        }
        if !u.reads.is_empty() {
            self.metric_on = true;
        }
        // rt_p2p's tick: the flush, then the connection's other timer reads (state 12's two, rt_p2p's)
        self.flush(true, &mut out);
        // (lane n19) the state's reads: 12 the keep-alive check and the switch's tLastRecv, 8/9 the switch's alone, 11
        // none (made 12)
        // (lane n29) the keep-alive check (12), the switch's read (4, 5, 8, 9, 12) and what the switch does (12 silent past
        // 30 s -> 2; 2 -> closed, event 6; 4 -> freed; 11 -> 12 with no read), then rt_p2p's read
        if let Some(c) = self.conn_rt.clone() {
            if c.keepalive_reads() {
                self.rt_read();
            }
            let t = c.switch_reads().then(|| self.rt_read());
            let sw = self.conn_rt.as_mut().unwrap().switch(t);
            if sw == Switch::Closed {
                self.left += 1;
            }
            for _ in 3..self.conn {
                self.rt_read();
            }
        } else {
            for _ in 1..self.conn {
                self.rt_read();
            }
        }
        // rt_p2p's poll hands DME the messages in read order: a ping request answered at once, (lane n18) DME's own
        // records after the read that made them
        for i in 0..=ping.len() {
            if i > 0 && ping[i - 1] == Some(true) {
                self.queue(1, 10, true, &mut out);
            }
            // (lane n19) a peer's p2p Ready: DME's connection callback (`func_0061D7A8` event 0 -> `func_00614B18`)
            // reads the clock once before its records
            if i > 0 && u.reads[i - 1] == (Rd::Data { flags: 0xC7, len: 20 }) {
                self.rt_read();
            }
            for d in u.dispatch.iter().filter(|d| d.after.min(ping.len()) == i) {
                self.queue(d.ty, d.len, true, &mut out);
                for _ in 0..d.pings {
                    self.queue(1, 10, true, &mut out);
                    self.rt_read();
                    self.ping_out += 1;
                }
            }
        }
        if self.metric_on {
            self.metric();
        }
        self.timer(self.voice);
        let stamp = self.rt_read();
        let tnow_ns = self.ns;
        let local = self.rt.local_of(stamp).unwrap_or(0);
        // after tNow: the pings (nSent a local read, then the message), the object pass, the answered pings
        for _ in 0..u.pings + pings(local) {
            self.rt_read();
            self.queue(1, 10, false, &mut out);
            self.ping_out += 1;
        }
        for (k, (ty, len)) in u.post.iter().enumerate() {
            let at = out.len();
            self.queue(*ty, *len, false, &mut out);
            for s in &mut out[at..] {
                s.post = k as u32 + 1;
            }
        }
        for p in &ping {
            if *p == Some(false) {
                self.rt_read();
                self.rt_read();
                self.rt_read();
            }
        }
        let after = ((self.ns - tnow_ns) / crate::clock::READ_NS) as u32 + 3;
        for _ in 0..3 {
            self.rt_read();
        }
        self.after = after;
        self.made += 1;
        self.last_made = true;
        (crate::census::Step { tnow_ns, local }, out)
    }
}

impl RtConn {
    /// A datagram the record shows this end sending (a taken update's: its header's flags and sequence, RT's stamp
    /// at the send): what the flush there did, as far as the clock-facing state goes.
    /// (lane n19) `key`: RT's key datagram (queued by `func_0063FA28` directly: it sets no awaited sequence).
    pub fn record_send(&mut self, stamp: (u32, u32), flags: u8, seq: u32, key: bool) {
        let ty = flags & 0x7F;
        if ty & 4 != 0 {
            if let Some(m) = self.ring.iter_mut().find(|m| m.ty & 4 != 0 && m.seq == seq) {
                m.sends = if m.sends == 0 { 2 } else { m.sends + 1 };
                m.stamp = stamp;
            } else {
                self.ring.push(RtMsg { ty, seq, len: if key { 64 } else { 0 }, sends: 2, stamp });
            }
            if !key && (self.await_seq == 0 || self.await_seq == seq) {
                self.await_seq = seq;
                self.sent_at = stamp;
            }
            self.next_seq = self.next_seq.max(seq.wrapping_add(1));
        } else {
            if let Some(i) = self.ring.iter().position(|m| m.sends == 0 && m.ty & 7 == ty & 7) {
                self.ring.remove(i);
            }
            if self.await_seq == 0 {
                self.sent_at = stamp;
            }
        }
        if ty & 1 != 0 {
            self.reliable = self.reliable.saturating_sub(1);
        }
        self.last_send = stamp;
    }

    /// A datagram the record shows RT reading on the connection (a taken update's).
    pub fn record_read(&mut self, stamp: (u32, u32), r: Rd) {
        match r {
            Rd::Data { flags, len } => {
                // the key exchange's (80 bytes) goes to `func_00640940`, which acks it itself or not
                if flags & 0x40 != 0 && flags & 4 != 0 && len != 80 {
                    self.ring.push(RtMsg { ty: 0x20, seq: 0, len: 5, sends: 0, stamp: (0, 0) });
                }
                if len != 80 {
                    self.last_recv = stamp;
                }
            }
            Rd::Ack => {
                let Some(i) = self.ring.iter().position(|m| m.sends != 0) else { return };
                let m = self.ring.remove(i);
                self.last_recv = stamp;
                if m.len == 64 && m.ty == 0x44 && self.state != 12 {
                    self.state = 11;
                }
                if self.await_seq != 0 && m.seq == self.await_seq {
                    let e = elapsed_ms(self.sent_at, stamp);
                    let (srtt, rttvar) = if self.srtt == 0 {
                        (e, e >> 1)
                    } else {
                        ((self.srtt * 7 + e) >> 3, (self.rttvar * 3 + (self.srtt as i32 - e as i32).unsigned_abs()) >> 2)
                    };
                    self.srtt = srtt;
                    self.rttvar = rttvar;
                    self.await_seq = 0;
                    self.rto = (srtt + rttvar.max(1)).min(500);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::census::Census;

    /// A stamp `ms` milliseconds after (0, 0) (RT's (seconds, microseconds)).
    fn ms(ms: u32) -> (u32, u32) {
        (ms / 1000, (ms % 1000) * 1000)
    }

    #[test]
    fn silence() {
        // (lane n29) rt_udp.c:1150: more than 30,000 ms since tLastRecv makes state 2 -- exactly 30,000 does not; the
        // next tick's case 2 closes it (event 6), and a closed one is freed once its tLastRecv is more than 10 s old
        let mut c = RtConn { last_recv: ms(5_000), ..RtConn::default() };
        assert_eq!(c.switch(Some(ms(35_000))), Switch::Kept);
        assert_eq!(c.state, 12);
        assert_eq!(c.switch(Some(ms(35_001))), Switch::Silent);
        assert_eq!(c.state, 2);
        assert!(!c.keepalive_reads() && !c.switch_reads(), "state 2 reads neither");
        assert_eq!(c.switch(None), Switch::Closed);
        assert_eq!(c.state, 4);
        assert_eq!(c.switch(Some(ms(35_100))), Switch::Freed, "silent 30 s already: freed at the first state-4 read");
        assert_eq!(c.state, 0);
        // a datagram read restarts the silence (taken path)
        let mut c = RtConn { last_recv: ms(0), ..RtConn::default() };
        c.record_read(ms(20_000), Rd::Data { flags: 0xC1, len: 26 });
        assert_eq!(c.switch(Some(ms(40_000))), Switch::Kept);
        // the key exchange's datagram (80 bytes) stamps nothing
        c.record_read(ms(45_000), Rd::Data { flags: 0x40, len: 80 });
        assert_eq!(c.switch(Some(ms(50_001))), Switch::Silent);
    }

    #[test]
    fn silence_reads() {
        // (lane n29) RT's reads past the flush gate in a quiet connected update (`conn` 4), by state -- the record ctc4/1's
        // `rt_time_elapsed_msecs` counts less the metric's one: 12 four (the gate, the keep-alive, the switch, rt_p2p's),
        // 2 two (16856), 4 three (16858), 0 one (16859 on: the flush returns before its gate)
        let reads = |state: u8, last_recv: (u32, u32)| {
            let mut c = Census::new(0, 2000);
            c.conn = 4;
            c.conn_rt = Some(RtConn { state, last_recv, ..RtConn::default() });
            c.conn_rt.as_mut().unwrap().last_send = c.rt_read();
            let ns = c.ns;
            let (_, out) = c.update_conn(&crate::census::Between::default(), &ConnUpdate::default(), &mut |_| 0);
            assert!(out.is_empty());
            // L1, then the connection's reads, then tNow and L3, L4, NetGetTime's
            ((c.ns - ns) / crate::clock::READ_NS - 1 - 4, c.conn_rt.as_ref().unwrap().state, c.left)
        };
        let now = Census::new(0, 2000).stamp_at(2000);
        assert_eq!(reads(12, now), (4, 12, 0));
        assert_eq!(reads(2, now), (2, 4, 1), "event 6: the peer left");
        assert_eq!(reads(4, now), (3, 4, 0), "the switch reads; not yet 10 s (the free: `silence`)");
        assert_eq!(reads(0, now), (1, 0, 0));
    }

    #[test]
    fn flush_gate() {
        // a payload queued within 30 ms of the last send waits (one gate read); a flush-now one goes at once: the gate
        // read, rt_comm_send_to's metric read, tSent's start (nothing awaited, sequence 0) and tLastSend's stamp
        let mut c = Census::new(0, 2000);
        c.conn_rt = Some(RtConn::default());
        let mut out = Vec::new();
        c.conn_rt.as_mut().unwrap().last_send = c.rt_read();
        let ns = c.ns;
        c.queue(0x00, 10, true, &mut out);
        assert!(out.is_empty());
        assert_eq!(c.ns, ns + crate::clock::READ_NS);
        c.queue(0x01, 10, true, &mut out);
        assert_eq!(out.len(), 2, "the flush-now payload takes the waiting one with it");
        assert_eq!(c.conn_rt.as_ref().unwrap().reliable, 0);
    }
}
