//! The voice library's group messages (rt_audio: audio.c, grid.c), on its own rt_udp endpoint -- shared slot 1
//! (audio.c:1427: the socket's options start `nTry` 1, which rt_udp takes as the shared slot, `nShared`), sent
//! unconnected, one message a datagram (`func_00610FA0`).
//!
//! A message is `GRID_HEADER` (8 bytes: the type with 0x80 set, the group, the body's length, the sender's id, a
//! sequence) and the body; the frame types 32-35, 47 and 48 carry 4 header bytes more (audio.c:711). Bodies by type,
//! from their senders: 1 and 2 the sender's group (`func_00611E70`, a u16: a greeting and its answer, grid.c:473,
//! 780); 3 the group's clock {0, now} and 4 its echo (grid.c:497, 788); 5 `GRID_SLOTS` (grid.c:1046); 9 and 10 the
//! group joined / left (audio.c:980, 1005). Types without a body (8, 12, 14, 15, 16 ...) carry nothing else.

use crate::Error;
use crate::wire::{Pad, Rd, Wire, wire_struct};

wire_struct! {
    /// The message header (`GRID_HEADER`, grid.c:127). `ty` is sent with 0x80 set (`func_00624BE0`).
    Header { ty: u8, grid: u8, len: u16, src: u16, seq: u16 }
}

wire_struct! {
    /// Type 5's body (`GRID_SLOTS`, grid.c:1046): the free member slots. `x06` is never written (a stack local).
    Slots { size: u16, grid: u16, free: u16, x06: Pad<2>, id: i32 }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// Types 1, 2, 9, 10: a group id.
    Grid(u16),
    /// Types 3 and 4: the clock's pair (`struct { int a; int now; }`, a 0).
    Clock { a: i32, now: i32 },
    Slots(Slots),
    /// No body (length 0).
    Empty,
    /// A type whose body is not written here (none in the records): carried whole.
    Other(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub header: Header,
    /// The frame types' four header bytes more (not read here): opaque.
    pub ext: Option<Pad<4>>,
    pub body: Body,
}

impl Msg {
    pub fn ty(&self) -> u8 {
        self.header.ty & 0x7F
    }

    pub fn parse(b: &[u8]) -> Result<Msg, Error> {
        let mut r = Rd::new(b);
        let header = Header::get(&mut r)?;
        let ty = header.ty & 0x7F;
        let ext = if matches!(ty, 32..=35 | 47 | 48) { Some(Pad::get(&mut r)?) } else { None };
        if r.left() != header.len as usize {
            return Err(Error(format!("voice type {ty}: body {} bytes, header says {}", r.left(), header.len)));
        }
        let body = match (ty, header.len) {
            (_, 0) => Body::Empty,
            (1 | 2 | 9 | 10, 2) => Body::Grid(r.u16()?),
            (3 | 4, 8) => Body::Clock { a: i32::get(&mut r)?, now: i32::get(&mut r)? },
            (5, 12) => Body::Slots(Slots::get(&mut r)?),
            _ => Body::Other(r.rest().to_vec()),
        };
        Ok(Msg { header, ext, body })
    }

    pub fn write(&self, w: &mut Vec<u8>) {
        self.header.put(w);
        if let Some(e) = &self.ext {
            e.put(w);
        }
        match &self.body {
            Body::Grid(g) => g.put(w),
            Body::Clock { a, now } => {
                a.put(w);
                now.put(w);
            }
            Body::Slots(s) => s.put(w),
            Body::Empty => {}
            Body::Other(b) => w.extend_from_slice(b),
        }
    }

    pub fn opaque(&self) -> usize {
        self.ext.map_or(0, |e| e.opaque())
            + match &self.body {
                Body::Slots(s) => s.opaque(),
                Body::Other(b) => b.len(),
                _ => 0,
            }
    }
}
