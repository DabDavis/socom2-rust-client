//! The scratchpad as the packet builders use it (zsys_fifo.cpp): its two packet buffers
//! (499 quadwords each, the camera's frame block after them), `zSysSprGetPacket`'s
//! ring, `CSPR::Kick` / `CSPR::Copy`, and `zSysFifoKick`'s pad -- the memory itself, since a
//! packet sends quadwords it never writes (the buffer's history: 0x3B6870's tint quadword,
//! a fog-less object header's fog pair, the header's fourth word).
//!
//! A word is its value and, for a host pointer, what it points at ([`Ptr`]): the console's
//! (and the port's) addresses are not this side's, so they are carried symbolically and
//! compared by relocation (`tests/oracle.rs`). [`Word::Unknown`] is a word this side cannot
//! know (written by something it refused): never compared.

/// What a host pointer in a packet points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ptr {
    /// A position in an `_MDL.ZED`'s data ([`gamez::vis::Mdl::id`]): the archive is read
    /// in place, so one base per archive.
    Mdl { mdl: u16, pos: u32 },
    /// A byte in a texture's select block (head, `select_qwc` selects, end) by texture id.
    TexBlock { tex: u32, off: u32 },
    /// The `CTexture` itself (`m_gifSelect->u32[3] = this`).
    TexThis(u32),
    /// A blend list `SetBuffer` copied out (kind 8): the archive and the select's position.
    Blend { mdl: u16, pos: u32 },
    /// A byte of the saved texture selects' static (`data_004B4610`, 32 quadwords).
    Saved(u32),
    /// An address in the engine's image (static data: the z-write packets): the port maps the
    /// image at the console's addresses, so the value is the address itself.
    Image(u32),
    /// A cloned mesh's palette matrix (`m_palette[idx]`, `new CMatrix` each: one value per
    /// matrix), by the SEAL's world child and the index.
    Palette { seal: u16, idx: u16 },
    /// A render map's 208-byte GS packet (`m_packet`, its own allocation): the template
    /// (`data_003DFD40`) as its constructor patched it, the PRIM word Update wrote (6 or 0).
    RenderMap { map: u16, prim: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Word {
    V(u32),
    P(Ptr),
    Unknown,
}

impl Word {
    pub fn v(self) -> Option<u32> {
        match self {
            Word::V(v) => Some(v),
            _ => None,
        }
    }
    /// The value, a pointer as 0 (where only the low bits are tested -- a DMA tag's id).
    pub fn bits(self) -> u32 {
        match self {
            Word::V(v) => v,
            _ => 0,
        }
    }
}

pub type Q = [Word; 4];

pub fn q(w: [u32; 4]) -> Q {
    w.map(Word::V)
}

pub fn qf(f: [f32; 4]) -> Q {
    f.map(|x| Word::V(x.to_bits()))
}

/// The scratchpad's quadwords (0x70000000 + 16 * index).
pub const SPR_QW: usize = 1024;
/// `SPR_PACKET_SIZE / 16`: one packet buffer.
pub const PACKET_QW: u32 = 499;
/// `zSys.sprPacketEnd`: 0x70001F20 and 0x70003E50, as quadword indices.
pub const PACKET_END: [u32; 2] = [0x1F2, 0x3E5];
/// The camera's frame block (0x70003E60).
pub const FRAME_AT: u32 = 0x3E6;

#[derive(Clone, Debug)]
pub struct Spr {
    pub mem: Vec<Q>,
    /// `zSys.sprPx`.
    pub px: u32,
    /// `sprBeingKicked` (a quadword index; none at first).
    pub being_kicked: Option<u32>,
    /// `CSPR::m_sprPacket`, `CSPR::m_sprPacketEnd`.
    pub packet: u32,
    pub packet_end: u32,
    /// Every kick since the last [`Spr::take`]: its quadwords as fromSPR moved them.
    pub kicks: Vec<Vec<Q>>,
    /// A negative control's switch: each packet begun in a zeroed buffer (the buffers'
    /// history forgotten) -- what a builder that wrote fresh memory would send.
    pub forget: bool,
}

impl Default for Spr {
    fn default() -> Self {
        Spr::new()
    }
}

impl Spr {
    /// Op 15's start: both packet buffers 0, the ring at its first buffer, nothing kicked.
    pub fn new() -> Spr {
        Spr {
            mem: vec![q([0; 4]); SPR_QW],
            px: 0,
            being_kicked: None,
            packet: 0,
            packet_end: 0,
            kicks: vec![],
            forget: false,
        }
    }

    pub fn at(&self, i: u32) -> Q {
        self.mem[(i as usize) & (SPR_QW - 1)]
    }
    pub fn set(&mut self, i: u32, v: Q) {
        self.mem[(i as usize) & (SPR_QW - 1)] = v;
    }
    pub fn set_word(&mut self, i: u32, w: usize, v: Word) {
        self.mem[(i as usize) & (SPR_QW - 1)][w] = v;
    }
    pub fn word(&self, i: u32, w: usize) -> Word {
        self.mem[(i as usize) & (SPR_QW - 1)][w]
    }

    /// `zSysSprGetPacket(end)`: the buffer the ring is at, the other when that one is being
    /// kicked; its end set when asked; the ring moved on.
    pub fn get_packet(&mut self, set_end: bool) -> u32 {
        let mut w = self.px * PACKET_QW;
        if Some(w) == self.being_kicked {
            self.px ^= 1;
            w = self.px * PACKET_QW;
        }
        if set_end {
            self.packet_end = PACKET_END[self.px as usize] - 1;
        }
        if self.forget {
            for i in w..w + PACKET_QW {
                self.set(i, q([0; 4]));
            }
        }
        self.px ^= 1;
        w
    }

    /// `zSysFifoKick(packet, qwc)`: a packet in the buffers ending on a tag of id 1-3 or
    /// 5-7 (word 0's bits 28-29) gets the pad tag after it (cnt 0, its address 0x11111111);
    /// then fromSPR takes the quadwords.
    pub fn fifo_kick(&mut self, packet: u32, mut qwc: u32) {
        self.being_kicked = Some(packet);
        if packet < 2 * PACKET_QW {
            let tail = packet + qwc;
            let last = self.word(tail.wrapping_sub(1), 0);
            if matches!(last, Word::Unknown) || last.bits() & 0x3000_0000 != 0 {
                self.set(tail, q([0x1000_0000, 0x1111_1111, 0, 0]));
                qwc += 1;
            }
        }
        let k = (0..qwc).map(|i| self.at(packet + i)).collect();
        self.kicks.push(k);
    }

    /// `CSPR::Kick(end, getNew)`.
    pub fn kick(&mut self, end: u32, get_new: bool) -> u32 {
        let n = end as i32 - self.packet as i32;
        if n > 0 {
            self.fifo_kick(self.packet, n as u32);
            if get_new {
                self.packet = self.get_packet(true);
            }
        }
        self.packet
    }

    /// `CSPR::Copy(to, from, qwc)`.
    pub fn copy(&mut self, to: u32, from: &[Q]) -> u32 {
        for (i, v) in from.iter().enumerate() {
            self.set(to + i as u32, *v);
        }
        to + from.len() as u32
    }

    /// The quadwords left past a cursor (`SprRoom`: unsigned).
    pub fn room(&self, p: u32) -> u32 {
        self.packet_end.wrapping_sub(p)
    }

    /// The kicks since the last take.
    pub fn take(&mut self) -> Vec<Vec<Q>> {
        std::mem::take(&mut self.kicks)
    }
}
