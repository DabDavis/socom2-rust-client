//! RT's UDP datagrams (rt_udp.c) and a session that reads and writes them.
//!
//! A datagram is `RT_UDP_HEADER` (12 bytes: flags, the shared endpoint slot, the payload's length, the
//! connection's session id, a sequence), the payload, and -- when flag 0x80 is set and the payload is not empty --
//! the key master's 4-byte trailer AFTER the payload (rt_udp.c:1383, 1470; the receive 0x6404D8 reads it there).
//! The send (`func_006400A8`) seals a payload on a connection once a key is there (KM_Encrypt; the key exchange's
//! datagram under the peer's public key or the title's software key: its own key held off while it is sealed).
//!
//! The flags (rt_udp.c:164): 1 and 4 reliable (each a sequence of its own, `func_0063F948`), 2 sequenced, 8 a
//! keep-alive, 0x10 close, 0x20 an acknowledgement (its payload the acknowledged datagram's flags byte and
//! sequence, `func_00641308`), 0x40 a connection's datagram (`func_0063E928`), 0x80 sealed. A payload is, by
//! where it goes:
//! - shared slot 1: the voice library's endpoint ([`crate::voice`]);
//! - the key exchange: `(word0 & 0xFFFF8000) == 0x408000` -- the shared byte's top bit and a 64-byte payload
//!   (`func_00640940`): the sender's RC key;
//! - an acknowledgement (flag 0x20);
//! - on a connection, rt_p2p's own message when it starts with the magic ([`crate::p2p`]);
//! - else DME's records ([`crate::dme`]): rt_p2p's `pfnData`, or `pfnDatagram` for an unconnected one.
//!
//! Unreliable payloads queued together are appended into one datagram (`func_0063FC08`): DME's records simply run
//! on, which `dme::parse` reads as they come.

use crate::crypt::{self, KeyClass, KeyPair, RcKey};
use crate::wire::Rd;
use crate::{Error, app, dme, p2p, voice};

pub const SEALED: u8 = 0x80;
pub const ACK: u8 = 0x20;
pub const CONNECTION: u8 = 0x40;

/// How the payload went out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seal {
    /// No trailer (flag 0x80 clear, or an empty payload).
    Clear,
    /// KM_Encrypt's trailer: the class's bits and the plaintext's hash, recomputed when written. `key` is the
    /// session's index of the RC key used ([`Session::keys`]) for [`KeyClass::Peer`].
    Sealed { class: KeyClass, key: Option<usize> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// The key exchange's 64-byte RC key (`func_00640940`).
    Key(Box<RcKey>),
    /// An acknowledgement: the datagram's flags byte and sequence. `appended`: DME records the send queue appended
    /// to the queued acknowledgement (`func_0063E928` joins an unreliable payload to a queued datagram whose
    /// `flags & 7` match -- an ack's are 0, as a connection's unreliable data's), which the receiver never hands
    /// up: with 0x20 and not 0x40 the receive (0x6404D8) reads the ack and stops. Seen twice in the records.
    Ack { flags: u8, seq: u32, appended: Vec<dme::Record> },
    Voice(voice::Msg),
    P2p(p2p::Msg),
    Dme(Vec<dme::Record>),
}

/// One datagram, every byte of it a field here (the payload's length is the body's; the trailer the seal's).
#[derive(Clone, Debug, PartialEq)]
pub struct Datagram {
    /// The header's flags as sent, 0x80 included.
    pub flags: u8,
    pub shared: u8,
    pub id: u32,
    pub seq: u32,
    pub seal: Seal,
    pub body: Body,
}

impl Datagram {
    /// (lane n15's netcmp; a library function since lane n32) The datagram's fields as text, the bytes the sender
    /// never writes masked: every `Pad`, and every `Str`'s bytes past its NUL (a `strcpy` into an unzeroed buffer).
    /// Two datagrams equal by this are the same message; the masked bytes are the sending host's stack and heap.
    /// (lane n36) And a Hit's `junk` (HitPacket's byte 7 bits 5-7: SendHitMessage writes only `part : 4` and `flag : 1`
    /// of its stack local -- ckl1's port Hits carry 3 there, ours 0).
    pub fn masked(&self) -> String {
        let d = self;
        let s = format!("{:?}", (d.flags, d.shared, d.id, d.seq, &d.seal, &d.body));
        let mut j = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(at) = rest.find("junk: ") {
            j.push_str(&rest[..at + 6]);
            let n = rest[at + 6..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - at - 6);
            j.push_str("..");
            rest = &rest[at + 6 + n..];
        }
        j.push_str(rest);
        let s = j;
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        loop {
            let p = rest.find("Pad([");
            let t = rest.find("Str([");
            let Some(at) = [p, t].into_iter().flatten().min() else { break };
            out.push_str(&rest[..at + 5]);
            let end = at + 5 + rest[at + 5..].find("])").expect("a closed array");
            let body = &rest[at + 5..end];
            if Some(at) == t {
                // the text up to its NUL kept
                let bytes: Vec<&str> = body.split(", ").collect();
                let n = bytes.iter().position(|b| *b == "0").unwrap_or(bytes.len());
                out.push_str(&bytes[..n].join(", "));
                out.push_str(if n < bytes.len() { ", 0, ..])" } else { "])" });
            } else {
                out.push_str("..])");
            }
            rest = &rest[end + 2..];
        }
        out.push_str(rest);
        out
    }

    /// The bytes no named field covers or the sender never wrote (padding, uninitialised members).
    pub fn opaque(&self) -> usize {
        match &self.body {
            Body::Voice(m) => m.opaque(),
            Body::P2p(m) => m.opaque(),
            Body::Dme(recs) | Body::Ack { appended: recs, .. } => recs.iter().map(|r| r.opaque()).sum(),
            _ => 0,
        }
    }

    /// What it is, for a report: its body's kind and each record's, with the opaque bytes of each.
    pub fn kinds(&self) -> Vec<(String, usize)> {
        match &self.body {
            Body::Key(_) => vec![("rt key".into(), 0)],
            Body::Ack { appended, .. } => {
                let mut v = vec![("rt ack".to_string(), 0)];
                v.extend(appended.iter().map(|r| (format!("{} (appended to an ack)", r.kind()), r.opaque())));
                v
            }
            Body::Voice(m) => vec![(format!("voice {}", m.ty()), m.opaque())],
            Body::P2p(m) => vec![(m.name().into(), m.opaque())],
            Body::Dme(recs) => recs.iter().map(|r| (r.kind(), r.opaque())).collect(),
        }
    }

    pub fn messages(&self) -> impl Iterator<Item = &app::Msg> {
        let recs: &[dme::Record] = match &self.body {
            Body::Dme(r) => r,
            _ => &[],
        };
        recs.iter().filter_map(|r| match r {
            dme::Record::App(m) => Some(m),
            _ => None,
        })
    }
}

fn is_key(flags_shared_len: (u8, u8, u16)) -> bool {
    let (_, shared, len) = flags_shared_len;
    shared & 0x80 != 0 && len == 64
}

/// One console's view of its peers: the title's software key pair (off the disc) and the RC keys each peer's key
/// exchange carried, in the order they were seen.
#[derive(Clone)]
pub struct Session {
    pub software: KeyPair,
    keys: Vec<(String, RcKey)>,
}

impl Session {
    pub fn new(software: KeyPair) -> Self {
        Session { software, keys: Vec::new() }
    }

    /// The RC keys seen, with the peer each was exchanged with.
    pub fn keys(&self) -> &[(String, RcKey)] {
        &self.keys
    }

    /// The keys a datagram with `peer` may be sealed with, the exchange's winner first: each end keeps the greater
    /// of its own key and the one it is sent (`func_0062FDD8`, rt_udp.c:1694), and a datagram sealed before the
    /// other end has it is under the older one -- `KM_Decrypt`'s hash says which.
    fn candidates(&self, peer: &str) -> Vec<usize> {
        let mut c: Vec<usize> = (0..self.keys.len()).filter(|&i| self.keys[i].0 == peer).collect();
        c.sort_by(|&a, &b| crypt::key_order(&self.keys[b].1, &self.keys[a].1));
        c
    }

    /// A datagram exchanged with `peer` (its address: the other end of the line), sent or received.
    pub fn decode(&mut self, peer: &str, dg: &[u8]) -> Result<Datagram, Error> {
        let mut r = Rd::new(dg);
        let (flags, shared, len, id, seq) = (r.u8()?, r.u8()?, r.u16()?, r.u32()?, r.u32()?);
        let sealed = flags & SEALED != 0 && len != 0;
        let want = 12 + len as usize + if sealed { 4 } else { 0 };
        if dg.len() != want {
            return Err(Error(format!("datagram of {} bytes, the header says {want}", dg.len())));
        }
        let mut payload = dg[12..12 + len as usize].to_vec();
        let seal = if sealed {
            let t = u32::from_le_bytes(dg[dg.len() - 4..].try_into().unwrap());
            let class = KeyClass::of(t).ok_or_else(|| Error(format!("trailer {t:08x}: no key class")))?;
            match class {
                KeyClass::Clear => {
                    if crypt::hash29(&payload) != t {
                        return Err(Error("clear trailer: hash differs".into()));
                    }
                    Seal::Sealed { class, key: None }
                }
                KeyClass::Software => {
                    payload = crypt::rsa_open(&self.software, t, &payload)
                        .ok_or_else(|| Error("software-key datagram: the hash differs after RSA".into()))?;
                    Seal::Sealed { class, key: None }
                }
                KeyClass::Peer => {
                    let mut found = None;
                    for i in self.candidates(peer) {
                        let mut p = payload.clone();
                        crypt::rc_decrypt(&self.keys[i].1, t, &mut p);
                        if crypt::trailer(class, &p) == t {
                            found = Some((i, p));
                            break;
                        }
                    }
                    let (i, p) = found.ok_or_else(|| Error(format!("RC-sealed datagram: none of {peer}'s keys opens it")))?;
                    payload = p;
                    Seal::Sealed { class, key: Some(i) }
                }
                KeyClass::Session | KeyClass::PeerPublic => {
                    return Err(Error(format!("{class:?}-sealed datagram: that key is not on the wire")));
                }
            }
        } else {
            Seal::Clear
        };
        let body = if is_key((flags, shared, len)) {
            let k: RcKey = payload[..].try_into().unwrap();
            if !self.keys.iter().any(|(p, x)| p == peer && *x == k) {
                self.keys.push((peer.to_string(), k));
            }
            Body::Key(Box::new(k))
        } else if shared & 0x7F == 1 {
            Body::Voice(voice::Msg::parse(&payload)?)
        } else if flags & ACK != 0 {
            if payload.len() < 5 {
                return Err(Error(format!("ack of {} bytes", payload.len())));
            }
            let appended = dme::parse(&payload[5..])?;
            Body::Ack { flags: payload[0], seq: u32::from_le_bytes(payload[1..5].try_into().unwrap()), appended }
        } else if flags & CONNECTION != 0 && p2p::Msg::is(&payload) {
            Body::P2p(p2p::Msg::parse(&payload)?)
        } else {
            Body::Dme(dme::parse(&payload)?)
        };
        Ok(Datagram { flags, shared, id, seq, seal, body })
    }

    /// The payload's plaintext.
    pub fn payload(d: &Datagram) -> Result<Vec<u8>, Error> {
        let mut p = Vec::new();
        match &d.body {
            Body::Key(k) => p.extend_from_slice(&k[..]),
            Body::Ack { flags, seq, appended } => {
                p.push(*flags);
                p.extend_from_slice(&seq.to_le_bytes());
                dme::write(appended, &mut p)?;
            }
            Body::Voice(m) => m.write(&mut p),
            Body::P2p(m) => m.write(&mut p),
            Body::Dme(recs) => dme::write(recs, &mut p)?,
        }
        Ok(p)
    }

    /// The datagram's bytes: the header, the payload sealed as `seal` says, the trailer.
    pub fn encode(&self, d: &Datagram) -> Result<Vec<u8>, Error> {
        let mut p = Self::payload(d)?;
        let len = u16::try_from(p.len()).map_err(|_| Error("payload over 64 KB".into()))?;
        let mut out = vec![d.flags, d.shared];
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&d.id.to_le_bytes());
        out.extend_from_slice(&d.seq.to_le_bytes());
        match d.seal {
            Seal::Clear => out.extend_from_slice(&p),
            Seal::Sealed { class, key } => {
                let t = crypt::trailer(class, &p);
                match class {
                    KeyClass::Clear => {}
                    KeyClass::Software => p = crypt::rsa_seal(&self.software.modulus, &p),
                    KeyClass::Peer => {
                        let k = key.and_then(|i| self.keys.get(i)).ok_or_else(|| Error("RC seal: no such key".into()))?;
                        crypt::rc_encrypt(&k.1, t, &mut p);
                    }
                    _ => return Err(Error(format!("{class:?}: cannot seal"))),
                }
                out.extend_from_slice(&p);
                out.extend_from_slice(&t.to_le_bytes());
            }
        }
        Ok(out)
    }
}
