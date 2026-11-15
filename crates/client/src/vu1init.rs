//! VU1 as the engine leaves it before its first frame, made from the disc: `zRndrInit`
//! (decomp/src/gamez/zrender/zrndr_init.cpp, OVL1 0x335FD0) fills VU1's data memory with
//! 0xCD -- 1024 quadwords, from the EE (`0x1100C000`), not through VIF1 -- then sends two DMA
//! source chains to VIF1, `vu1_DataSegment1` (r0001 OVL1 0x3DBFE0) first and
//! `vu1_CodeSegment1` (0x3D8270) second, each by its physical address and each waited for
//! (`sceDmaSync`). zSysReset leaves the VIF1 channel in chain mode with TTE on
//! (zsys_init.cpp: `DmaToVif1->chcr.MOD = 1, TTE = 1`), so each tag's upper doubleword goes to
//! VIF1 as two VIF codes ahead of its data (platform/dmac.c's `run_chain`).
//!
//! Both chains are in the decrypted OVL1 image (`overlay::Overlays::ftscore`): each is a single
//! `end` tag, its quadwords following it. The data chain's tag carries BASE 0x1A8 and OFFSET
//! 0x12C (the double buffer's two halves); the code chain's a NOP and an MPG's head, its data the
//! rest of the microcode. Nothing else the start-up does reaches VIF1 or VU1 before the first
//! frame's camera block except what [`compare`] reports (CVisual::Init and CMesh::Init touch
//! neither: they size vectors).

use overlay::Overlays;
use vu::{Vif1, VifHost, Vu1};

/// r0001's `vu1_DataSegment1` (decomp/data.txt: OVL1, zRndrInit's first send).
pub const DATA_SEGMENT1: u32 = 0x003D_BFE0;
/// r0001's `vu1_CodeSegment1` (decomp/data.txt: OVL1, zRndrInit's second send).
pub const CODE_SEGMENT1: u32 = 0x003D_8270;

/// The marker zRndrInit fills VU1's data memory with.
pub const FILL: u32 = 0xCDCD_CDCD;

/// Guest memory a DMA chain is read from: the two overlay images at their slots.
pub struct Guest<'a> {
    pub ovl: &'a Overlays,
}

impl Guest<'_> {
    /// The quadword at a physical address (`& 0x0FFFFFFF`, as zRndrInit masks the KSEG bits off).
    pub fn qw(&self, addr: u32) -> Option<[u32; 4]> {
        let a = addr & 0x0FFF_FFFF;
        let b = self.ovl.ftscore.at(a, 16).or_else(|| self.ovl.zsealetc.at(a, 16))?;
        Some(std::array::from_fn(|k| u32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())))
    }
}

/// Why a chain could not be walked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainError {
    /// A tag or its data at an address no image holds.
    Unmapped(u32),
    /// A third nested `call` (the DMAC's ASR holds two).
    CallDepth(u32),
    /// More tags than any chain the engine sends (a loop in the chain).
    Runaway,
}

/// A DMA source chain to VIF1 with TTE on (platform/dmac.c's `run_chain` for channel 1, which
/// the DMAC does): each tag's upper doubleword as two VIF words, then its data -- after the tag
/// for cnt/next/call/ret/end, at its address for ref/refs/refe -- until `end`, `refe`, or a `ret`
/// with nothing pushed. The VIF1 words, in order.
pub fn walk_chain(g: &Guest, start: u32) -> Result<Vec<u32>, ChainError> {
    let mut out = Vec::new();
    let mut t = start & 0x0FFF_FFFF;
    let mut asr: Vec<u32> = Vec::new();
    let data = |out: &mut Vec<u32>, at: u32, qwc: u32| -> Result<(), ChainError> {
        for k in 0..qwc {
            let a = at.wrapping_add(16 * k);
            out.extend(g.qw(a).ok_or(ChainError::Unmapped(a))?);
        }
        Ok(())
    };
    for _ in 0..100_000 {
        let tag = g.qw(t).ok_or(ChainError::Unmapped(t))?;
        let (qwc, id, addr) = (tag[0] & 0xFFFF, (tag[0] >> 28) & 7, tag[1] & 0x0FFF_FFFF);
        out.extend_from_slice(&tag[2..4]);
        match id {
            0 => {
                data(&mut out, addr, qwc)?;
                return Ok(out);
            }
            1 => {
                data(&mut out, t + 16, qwc)?;
                t += 16 + 16 * qwc;
            }
            2 => {
                data(&mut out, t + 16, qwc)?;
                t = addr;
            }
            3 | 4 => {
                data(&mut out, addr, qwc)?;
                t += 16;
            }
            5 => {
                data(&mut out, t + 16, qwc)?;
                if asr.len() >= 2 {
                    return Err(ChainError::CallDepth(t));
                }
                asr.push(t + 16 + 16 * qwc);
                t = addr;
            }
            6 => {
                data(&mut out, t + 16, qwc)?;
                match asr.pop() {
                    Some(r) => t = r,
                    None => return Ok(out),
                }
            }
            _ => {
                data(&mut out, t + 16, qwc)?;
                return Ok(out);
            }
        }
    }
    Err(ChainError::Runaway)
}

/// VU1 and VIF1 after zRndrInit: VU1 out of reset (`vu1_reset`: all zero but VF0.w), its data
/// memory 0xCD, the data chain then the code chain fed to VIF1. Any launch the chains made would
/// be reported to `host` (they make none: neither carries an MSCAL).
pub fn start(ovl: &Overlays, host: &mut impl VifHost) -> Result<(Vif1, Vu1), ChainError> {
    let g = Guest { ovl };
    let mut vu = Vu1::new();
    vu.mem.fill(FILL);
    let mut vif = Vif1::new();
    for seg in [DATA_SEGMENT1, CODE_SEGMENT1] {
        let words = walk_chain(&g, seg)?;
        vif.feed(&words, &mut vu, host);
    }
    Ok((vif, vu))
}

/// A difference between two VU1/VIF1 states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diff {
    /// A VIF1 state word (`vif1_state`'s order: code, need, got, mpg_addr, mask, row[4], col[4],
    /// mode, wl, cl, base, ofst, tops, top, itop, itops, then the buffer).
    Vif { word: usize, mine: u32, theirs: u32 },
    /// A `struct vu_state` word (vf0..vf31 x4, vi0..vi15, acc x4, q, p, i, mac, clip, status,
    /// top, itop, tpc).
    Reg { word: usize, mine: u32, theirs: u32 },
    /// A run of data memory words, [from, to).
    Mem { from: usize, to: usize },
    /// A run of micro memory words, [from, to).
    Micro { from: usize, to: usize },
}

/// `vif1_state`'s words for a VIF1 (the order [`Vif1::from_state_words`] reads).
pub fn vif_words(v: &Vif1) -> Vec<u32> {
    let mut w = vec![v.code, v.need, v.got, v.mpg_addr, v.mask];
    w.extend(v.row);
    w.extend(v.col);
    w.extend([v.mode, v.wl, v.cl, v.base, v.ofst, v.tops, v.top, v.itop, v.itops]);
    w.extend(&v.buf);
    w
}

fn runs(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < a.len().min(b.len()) {
        if a[i] != b[i] {
            let s = i;
            while i < a.len() && a[i] != b[i] {
                i += 1;
            }
            out.push((s, i));
        } else {
            i += 1;
        }
    }
    out
}

/// Every difference between this state and another's (e.g. op 15's flag-4 snapshot).
pub fn compare(vif: &Vif1, vu: &Vu1, their_vif: &[u32], their_regs: &[u32], their_mem: &[u32], their_micro: &[u32]) -> Vec<Diff> {
    let mut d = Vec::new();
    for (word, (&mine, &theirs)) in vif_words(vif).iter().zip(their_vif).enumerate() {
        if mine != theirs {
            d.push(Diff::Vif { word, mine, theirs });
        }
    }
    for (word, (&mine, &theirs)) in vu.state.to_words().iter().zip(their_regs).enumerate() {
        if mine != theirs {
            d.push(Diff::Reg { word, mine, theirs });
        }
    }
    d.extend(runs(&vu.mem, their_mem).into_iter().map(|(from, to)| Diff::Mem { from, to }));
    d.extend(runs(&vu.micro, their_micro).into_iter().map(|(from, to)| Diff::Micro { from, to }));
    d
}
