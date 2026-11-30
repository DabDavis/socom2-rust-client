//! rt_p2p's own messages (rt_p2p.c): on a connection, a payload whose first word is the magic 0xEFF0CDAB is the
//! layer's (`func_0063B708`), told apart by its length (`func_0063B9A0`): 112 a peer's description
//! (`RT_P2P_INFO`, memset before it is filled: `func_0063B5D0`), 4 the magic alone (the table joined,
//! `func_0063BED0`), 8 a tag (`RT_P2P_MSG`: its last three bytes never written, `func_0063A760`/`func_0063C138`),
//! 12 a peer's connection to drop (`RT_P2P_MSG2`: its last word never written, `func_0063C3D0`).

use crate::Error;
use crate::wire::{Pad, Rd, Str, Wire, wire_struct};

pub const MAGIC: u32 = 0xEFF0_CDAB;

wire_struct! {
    /// `RT_P2P_INFO` past the magic (0x6C bytes): a peer's two addresses and ports, its index, whether it is the
    /// sender itself, the table's answer to a joiner, two bytes of the memset's zeros, its public key.
    Info {
        address: Str<16>, address2: Str<16>, port: u16, port2: u16, index: i32, local: u8, joined: u8, x2e: [u8; 2],
        key: [u8; 64],
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Info(Box<Info>),
    Ready,
    Tag { tag: u8, pad: Pad<3> },
    Drop { first: i32, x08: Pad<4> },
}

impl Msg {
    pub fn is(b: &[u8]) -> bool {
        b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == MAGIC
    }

    pub fn name(&self) -> &'static str {
        match self {
            Msg::Info(_) => "p2p info",
            Msg::Ready => "p2p ready",
            Msg::Tag { .. } => "p2p tag",
            Msg::Drop { .. } => "p2p drop",
        }
    }

    pub fn parse(b: &[u8]) -> Result<Msg, Error> {
        let mut r = Rd::new(b);
        if r.u32()? != MAGIC {
            return Err(Error("p2p: no magic".into()));
        }
        let m = match b.len() {
            112 => Msg::Info(Box::new(Info::get(&mut r)?)),
            4 => Msg::Ready,
            8 => Msg::Tag { tag: r.u8()?, pad: Pad::get(&mut r)? },
            12 => Msg::Drop { first: i32::get(&mut r)?, x08: Pad::get(&mut r)? },
            n => return Err(Error(format!("p2p: a {n}-byte message (func_0063B9A0 knows 4, 8, 12, 112)"))),
        };
        Ok(m)
    }

    pub fn write(&self, w: &mut Vec<u8>) {
        MAGIC.put(w);
        match self {
            Msg::Info(i) => i.put(w),
            Msg::Ready => {}
            Msg::Tag { tag, pad } => {
                w.push(*tag);
                pad.put(w);
            }
            Msg::Drop { first, x08 } => {
                first.put(w);
                x08.put(w);
            }
        }
    }

    pub fn opaque(&self) -> usize {
        match self {
            Msg::Tag { .. } => 3,
            Msg::Drop { .. } => 4,
            _ => 0,
        }
    }
}
