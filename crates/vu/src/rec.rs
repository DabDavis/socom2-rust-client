//! The port's VU1 recordings (`PLAT_VU1_RECORD=path[,max[,from]]`, socom-port's `platform/vu1.c`),
//! read. Little-endian throughout:
//!
//! ```text
//! header   "VU1REC\0\0", u32 version (1), u32 0
//! records  u32 tag, u32 payload bytes, the payload
//!   1 SNAP     u32 field, u32 n + n words of VIF1 state (vif1_state: 22 registers, the 1028-word
//!              buffer), the registers (157 words, struct vu_state), data memory (16 KB), micro
//!              memory (16 KB). First, once
//!   2 VIF      VIF1 stream words in the order the VIF consumed them since the last record
//!   3 VIFRESET FBRST.RST written to VIF1
//!   4 VURESET  vu1_reset (registers zeroed, VF0.w 1.0)
//!   5 MICRO    micro memory (16 KB), when it changed since the last MICRO/SNAP
//!   6 LAUNCH   u32 launch number, u32 field, u32 pc (instruction pair), registers before,
//!              data memory before (delta against the previous LAUNCH's after, or SNAP's),
//!              u32 end pc, u32 cycle, u32 T, registers after, data memory after (delta against
//!              before), u32 kicks, each u32 quadword, u32 count, count quadwords
//!   7 EEMEM    data memory written by the EE itself, not VIF1 or VU1 (zRndrInit's 0xCD fill): a
//!              delta against what VIF1, VU1 and earlier EEMEMs made, where in the stream it was
//!              first seen (at a VIF code, or before an UNPACK lands)
//!   8 EEMICRO  micro memory written by the EE (16 KB), likewise
//!   delta: u32 runs, each u16 first quadword, u16 count, count quadwords
//! ```
//!
//! A record cut short at the end of the file (a killed run) ends it.

use crate::core::{STATE_WORDS, VuState};

pub const TAG_SNAP: u32 = 1;
pub const TAG_VIF: u32 = 2;
pub const TAG_VIFRESET: u32 = 3;
pub const TAG_VURESET: u32 = 4;
pub const TAG_MICRO: u32 = 5;
pub const TAG_LAUNCH: u32 = 6;
pub const TAG_EEMEM: u32 = 7;
pub const TAG_EEMICRO: u32 = 8;

/// Changed quadwords: (first quadword, the quadwords' words).
pub type Delta = Vec<(u16, Vec<u32>)>;

/// One recorded launch.
#[derive(Clone, Debug)]
pub struct Launch {
    pub index: u32,
    pub field: u32,
    pub pc: u32,
    pub before: VuState,
    pub mem_before: Delta,
    pub end_pc: u32,
    pub cycle: u32,
    pub t: u32,
    pub after: VuState,
    pub mem_after: Delta,
    /// (quadword, the packet's words)
    pub kicks: Vec<(u32, Vec<u32>)>,
}

/// The snapshot the recording starts from.
#[derive(Clone, Debug)]
pub struct Snap {
    pub field: u32,
    pub vif: Vec<u32>,
    pub state: VuState,
    pub mem: Vec<u32>,
    pub micro: Vec<u32>,
}

#[derive(Clone, Debug)]
pub enum Record {
    Snap(Box<Snap>),
    Vif(Vec<u32>),
    VifReset,
    VuReset,
    Micro(Vec<u32>),
    Launch(Box<Launch>),
    EeMem(Delta),
    EeMicro(Vec<u32>),
    /// A tag this reader does not know (kept, so a newer recorder's file still reads).
    Other(u32, Vec<u8>),
}

#[derive(Debug)]
pub enum RecError {
    Header,
    Truncated(&'static str),
}

impl std::fmt::Display for RecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecError::Header => write!(f, "not a VU1 recording (version 1)"),
            RecError::Truncated(w) => write!(f, "a record's payload ends inside its {w}"),
        }
    }
}
impl std::error::Error for RecError {}

struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cur<'_> {
    fn u32(&mut self, what: &'static str) -> Result<u32, RecError> {
        let s = self.b.get(self.at..self.at + 4).ok_or(RecError::Truncated(what))?;
        self.at += 4;
        Ok(u32::from_le_bytes(s.try_into().unwrap()))
    }
    fn words(&mut self, n: usize, what: &'static str) -> Result<Vec<u32>, RecError> {
        let s = self.b.get(self.at..self.at + n * 4).ok_or(RecError::Truncated(what))?;
        self.at += n * 4;
        Ok(s.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect())
    }
    fn state(&mut self) -> Result<VuState, RecError> {
        let w = self.words(STATE_WORDS, "registers")?;
        Ok(VuState::from_words(&w.try_into().unwrap()))
    }
    fn delta(&mut self) -> Result<Delta, RecError> {
        let runs = self.u32("delta")?;
        let mut d = Vec::with_capacity(runs as usize);
        for _ in 0..runs {
            let h = self.u32("delta run")?;
            let (first, count) = (h as u16, (h >> 16) as usize);
            d.push((first, self.words(count * 4, "delta data")?));
        }
        Ok(d)
    }
}

/// Applies a delta to data memory (words).
pub fn apply(mem: &mut [u32], d: &Delta) {
    for (first, w) in d {
        let a = *first as usize * 4;
        mem[a..a + w.len()].copy_from_slice(w);
    }
}

/// A recording's records, in order, from its bytes.
pub struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Result<Self, RecError> {
        if b.len() < 16 || &b[0..8] != b"VU1REC\0\0" || u32::from_le_bytes(b[8..12].try_into().unwrap()) != 1 {
            return Err(RecError::Header);
        }
        Ok(Reader { b, at: 16 })
    }

    /// How far the reader has got, in bytes.
    pub fn offset(&self) -> usize {
        self.at
    }
}

impl Iterator for Reader<'_> {
    type Item = Result<Record, RecError>;

    fn next(&mut self) -> Option<Self::Item> {
        let h = self.b.get(self.at..self.at + 8)?;
        let tag = u32::from_le_bytes(h[0..4].try_into().unwrap());
        let len = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        let p = self.b.get(self.at + 8..self.at + 8 + len)?; // cut short: the end
        self.at += 8 + len;
        let mut c = Cur { b: p, at: 0 };
        let r = (|| -> Result<Record, RecError> {
            Ok(match tag {
                TAG_SNAP => {
                    let field = c.u32("field")?;
                    let n = c.u32("vif state")? as usize;
                    let vif = c.words(n, "vif state")?;
                    let state = c.state()?;
                    let mem = c.words(4096, "data memory")?;
                    let micro = c.words(4096, "micro memory")?;
                    Record::Snap(Box::new(Snap {
                        field,
                        vif,
                        state,
                        mem,
                        micro,
                    }))
                }
                TAG_VIF => Record::Vif(c.words(len / 4, "vif words")?),
                TAG_VIFRESET => Record::VifReset,
                TAG_VURESET => Record::VuReset,
                TAG_MICRO => Record::Micro(c.words(4096, "micro memory")?),
                TAG_LAUNCH => {
                    let (index, field, pc) = (c.u32("launch")?, c.u32("field")?, c.u32("pc")?);
                    let before = c.state()?;
                    let mem_before = c.delta()?;
                    let (end_pc, cycle, t) = (c.u32("end pc")?, c.u32("cycle")?, c.u32("T")?);
                    let after = c.state()?;
                    let mem_after = c.delta()?;
                    let nk = c.u32("kicks")?;
                    let mut kicks = Vec::with_capacity(nk as usize);
                    for _ in 0..nk {
                        let (q, n) = (c.u32("kick")?, c.u32("kick")? as usize);
                        kicks.push((q, c.words(n * 4, "kick data")?));
                    }
                    Record::Launch(Box::new(Launch {
                        index,
                        field,
                        pc,
                        before,
                        mem_before,
                        end_pc,
                        cycle,
                        t,
                        after,
                        mem_after,
                        kicks,
                    }))
                }
                TAG_EEMEM => Record::EeMem(c.delta()?),
                TAG_EEMICRO => Record::EeMicro(c.words(4096, "micro memory")?),
                _ => Record::Other(tag, p.to_vec()),
            })
        })();
        Some(r)
    }
}
