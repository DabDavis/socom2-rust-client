//! The LAN game's wire, read and written byte for byte (lane netrs, milestone N2 of docs/lan-lane-scope.md).
//!
//! Layers, outermost first, each from the decomp (`src/lib/medius`, `src/gamez/zfts`, `src/gamez/znet`):
//! - [`rt`]: RT's UDP datagram -- header, payload, the key master's trailer -- and a [`rt::Session`] holding the
//!   keys a run exchanges, so the sealed payloads open ([`crypt`]: SHA-1, the RC cipher, 512-bit RSA);
//! - [`p2p`]: rt_p2p's own messages on a connection;
//! - [`voice`]: the voice library's group messages (its own endpoint, shared slot 1);
//! - [`dme`]: DME's records (row 0 its own, row 2 the application's), object updates by [`schema`];
//! - [`app`]: the game's application messages (Hit, Push Blend, the pickups, Game Signal ...) and the LAN lobby's.
//! - [`send`]: the send side -- one console's outgoing datagrams generated from what its game handed the network and
//!   what came in (the schedules, RT's ring and acks, the pings, the key exchange's answers, the seal).
//!
//! Bytes a sender never writes (struct padding, uninitialised members, the Hit's top three bits) are carried as
//! [`wire::Pad`] and counted by `opaque()`; a datagram whose bytes are all named fields has `opaque() == 0`.
//! A layout this crate does not know is refused (`Err`), never guessed: "Anim" (its length is ZAnim's), the
//! session key and a peer's private RSA key (not on the wire).

pub mod app;
pub mod census;
pub mod client;
pub mod clock;
pub mod crypt;
pub mod dme;
pub mod lint;
pub mod lobby;
pub mod mt;
pub mod p2p;
pub mod record;
pub mod recv;
pub mod rt;
pub mod rtconn;
pub mod schema;
pub mod send;
pub mod vlan;
pub mod voice;
pub mod wire;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}
