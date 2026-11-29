//! (lane vujit5) A launch's read and write sets, for running launches ahead of their turn on a copy of
//! VU1 ([`Vu1::run_tracked`]): what the run read before writing it -- data memory word by word (the
//! compiled handlers record it), registers by the blocks it ran (each plan's [`RegSum`], made from its
//! pairs' decode when the plan is) -- and what it wrote. A run made from a guessed start is the run from
//! the true start when every value it read before writing it is the same in both ([`Track::valid`]); its
//! effect is then its writes laid over the true state ([`Track::commit`]).
//!
//! What must hold: the read set is never smaller than what the run read (a missed read is a wrong
//! commit). The write set may be wrong either way -- `commit` refuses a register or word the run changed
//! outside it, and one inside it the run left at the guess's value where the guess and the truth differ
//! (not written, or written with the guess's value: the two cannot be told apart).

use super::*;

/// ACC's lanes (x bit 0 ... w bit 3) in [`RegSet::m`], and the single registers.
pub const R_ACC: u16 = 0xF;
pub const R_Q: u16 = 1 << 4;
pub const R_P: u16 = 1 << 5;
pub const R_I: u16 = 1 << 6;
pub const R_MAC: u16 = 1 << 7;
pub const R_CLIP: u16 = 1 << 8;
pub const R_STATUS: u16 = 1 << 9;

/// Registers by lane: VF r's component c at bit r * 4 + c of `vf`, VI k at bit k of `vi`, the rest in `m`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct RegSet {
    pub vf: u128,
    pub vi: u16,
    pub m: u16,
}

impl RegSet {
    #[inline(always)]
    fn or(&mut self, o: &RegSet) {
        self.vf |= o.vf;
        self.vi |= o.vi;
        self.m |= o.m;
    }
    #[inline(always)]
    fn and_not(&self, o: &RegSet) -> RegSet {
        RegSet {
            vf: self.vf & !o.vf,
            vi: self.vi & !o.vi,
            m: self.m & !o.m,
        }
    }
}

/// A block's registers: read before the block wrote them (`r`, relative to what was written before the
/// block), read whatever was written before (`ru`: the flags through their delayed instances), written.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct RegSum {
    r: RegSet,
    ru: RegSet,
    w: RegSet,
}

/// A dest mask's lanes (x = 8 ... w = 1) as bits x = 1 ... w = 8.
fn lanes(d: u8) -> u8 {
    ((d >> 3) & 1) | ((d >> 1) & 2) | ((d << 1) & 4) | ((d << 3) & 8)
}
fn vf_lanes(r: u8, d: u8) -> u128 {
    if r == 0 { 0 } else { (lanes(d) as u128) << ((r as u32 & 31) * 4) }
}

/// One pair: (in-order reads, reads of the block's start value -- a branch's VI through the history,
/// the launch-unconditional flag reads, writes).
fn pair(o: &Op, ev: u8) -> (RegSet, RegSet, RegSet, RegSet) {
    let (mut r, mut rb, ru, mut w) = (RegSet::default(), RegSet::default(), RegSet::default(), RegSet::default());
    for &s in &o.reads[..o.nreads as usize] {
        let s = s as usize;
        if s < RDY_VI {
            r.vf |= 1u128 << s;
        } else if o.branch {
            rb.vi |= 1 << ((s - RDY_VI) & 15);
        } else {
            r.vi |= 1 << ((s - RDY_VI) & 15);
        }
    }
    let ud = o.ud;
    if o.uh != UH_NOP {
        if matches!(o.uh, UH_MADD | UH_MSUB) {
            r.m |= lanes(ud) as u16;
        }
        if o.uh == UH_OUTER && o.uop == U_OPMSUB {
            r.m |= (lanes(ud) & 7) as u16;
        }
        // the I bit's write comes first in the pair (`exec`): its upper op reads the new I
        match o.ubs {
            BS_Q => r.m |= R_Q,
            BS_I if !o.ibit => r.m |= R_I,
            _ => {}
        }
        // CLIP's own read of the register (its shift) and the flag reads are counted as they run
        // ([`Track::clip_read`], [`Track::launch_end`])
        if ud != 0 {
            match o.uwhere {
                UW_VF => w.vf |= vf_lanes(o.ureg, ud),
                UW_ACC => w.m |= lanes(ud) as u16,
                _ => {}
            }
        }
        if o.umac && o.uh != UH_CVT && o.uh != UH_CLIP {
            w.m |= R_MAC;
        }
    }
    if o.ibit {
        w.m |= R_I;
    }
    if o.lname == L_MFP {
        r.m |= R_P;
    }
    // ELENG/ERLENG read x, y and z whatever the word's dest field says (the hazard list goes by the field)
    if matches!(o.lname, L_ELENG | L_ERLENG) {
        r.vf |= vf_lanes(o.ls, 0xE);
    }
    if o.wlvf_mask != 0 {
        w.vf |= vf_lanes(o.wlvf, o.wlvf_mask);
    }
    if o.wvi & 15 != 0 {
        w.vi |= 1 << (o.wvi & 15);
    }
    // Q and P made visible in the pair's ticks, before it runs (`step_fast`): its own reads see them
    let mut pre = RegSet::default();
    if ev & EV_Q != 0 {
        pre.m |= R_Q;
    }
    if ev & EV_P != 0 {
        pre.m |= R_P;
    }
    let r = r.and_not(&pre);
    w.or(&pre);
    (r, rb, ru, w)
}

/// A planned block's registers, from its pairs in order.
pub(super) fn block(dec: &[Op; MICROP], start: usize, pp: &[PairPlan]) -> RegSum {
    let mut s = RegSum::default();
    for (k, p) in pp.iter().enumerate() {
        let o = &dec[(start + k) & (MICROP - 1)];
        let (r, rb, ru, w) = pair(o, p.ev);
        s.r.or(&r.and_not(&s.w));
        s.r.or(&rb);
        s.ru.or(&ru);
        s.w.or(&w);
    }
    s
}

/// What a tracked run (or several in a row: the sets accumulate until [`Track::reset`]) read and wrote.
#[derive(Clone)]
pub struct Track {
    /// Data memory by quadword: the lanes (x bit 0) read before written, written.
    pub rd: Box<[u8; MEMQ]>,
    pub wr: Box<[u8; MEMQ]>,
    pub r: RegSet,
    pub w: RegSet,
    /// Every part of the run was tracked (a pair run outside the compiled blocks is not).
    pub ok: bool,
    /// CLIP ops run in the segment before the current launch; the write set's single registers at its start
    clips: usize,
    lw_m: u16,
}

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

/// Why a tracked run is not the true one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Run outside the tracked path.
    Untracked,
    /// A register (VF, VI, the rest) or a memory word it read differs.
    ReadVf,
    ReadVi,
    ReadMisc,
    ReadMem,
    /// A register or word written by the run where the guess and the truth differ, left at the guess's
    /// value (not written, or written with that value).
    Ambiguous,
    /// The run changed a register or word outside its write set (the write set incomplete).
    Unlisted,
}

impl Track {
    pub fn new() -> Self {
        Track {
            rd: Box::new([0; MEMQ]),
            wr: Box::new([0; MEMQ]),
            r: RegSet::default(),
            w: RegSet::default(),
            ok: true,
            clips: 0,
            lw_m: 0,
        }
    }

    pub fn reset(&mut self) {
        self.rd.fill(0);
        self.wr.fill(0);
        self.r = RegSet::default();
        self.w = RegSet::default();
        self.ok = true;
        self.clips = 0;
        self.lw_m = 0;
    }

    pub(super) fn launch_start(&mut self) {
        self.lw_m = self.w.m;
    }
    /// The launch's CLIP ops: the register's end value holds the four last results -- the segment's start
    /// value is in it until four have run.
    pub(super) fn launch_end(&mut self, nclip: usize) {
        if nclip > 0 {
            self.clips += nclip;
            if self.clips < 4 {
                self.r.m |= R_CLIP;
            }
            self.w.m |= R_CLIP;
        }
    }
    /// A MAC flag read from instance `src` of this launch (-1: its start value, the register).
    pub(super) fn mac_read(&mut self, src: isize) {
        if src < 0 && self.lw_m & R_MAC == 0 {
            self.r.m |= R_MAC;
        }
    }
    /// A clip flag read: instance `src` holds the results of the segment's CLIP ops up to it, and as many
    /// of the start value's as fewer than four of those.
    pub(super) fn clip_read(&mut self, src: isize) {
        if self.clips as isize + src + 1 < 4 {
            self.r.m |= R_CLIP;
        }
    }

    #[inline(always)]
    pub(super) fn fold(&mut self, s: &RegSum) {
        self.r.or(&s.r.and_not(&self.w));
        self.r.or(&s.ru);
        self.w.or(&s.w);
    }

    #[inline(always)]
    pub(super) fn mread(&mut self, q: usize, m: u8) {
        let q = q & (MEMQ - 1);
        self.rd[q] |= m & !self.wr[q];
    }
    #[inline(always)]
    pub(super) fn mwrite(&mut self, q: usize, m: u8) {
        self.wr[q & (MEMQ - 1)] |= m;
    }

    /// The run tracked from the guess (`gs`, `gm`) is the run from the truth (`ts`, `tm`): everything it
    /// read before writing it the same in both.
    pub fn valid(&self, gs: &VuState, gm: &[u32], ts: &VuState, tm: &[u32]) -> Result<(), Refusal> {
        if !self.ok {
            return Err(Refusal::Untracked);
        }
        let r = &self.r;
        if r.vf != 0 {
            for k in 1..32 {
                let l = (r.vf >> (k * 4)) as u8 & 15;
                for c in 0..4 {
                    if l >> c & 1 != 0 && gs.vf[k][c] != ts.vf[k][c] {
                        return Err(Refusal::ReadVf);
                    }
                }
            }
        }
        for k in 1..16 {
            if r.vi >> k & 1 != 0 && gs.vi[k] != ts.vi[k] {
                return Err(Refusal::ReadVi);
            }
        }
        if misc(gs, ts, r.m) != 0 || gs.status != ts.status && r.m & R_STATUS != 0 {
            return Err(Refusal::ReadMisc);
        }
        if (gs.top, gs.itop) != (ts.top, ts.itop) {
            return Err(Refusal::ReadMisc);
        }
        for (q, &m) in self.rd.iter().enumerate() {
            if m != 0 {
                for c in 0..4 {
                    if m >> c & 1 != 0 && gm[q * 4 + c] != tm[q * 4 + c] {
                        return Err(Refusal::ReadMem);
                    }
                }
            }
        }
        Ok(())
    }

    /// The run's writes laid over the truth: `ss`/`sm` the tracked run's end, `gs`/`gm` its start (the
    /// guess). Checked first, nothing changed on a refusal.
    pub fn commit(&self, gs: &VuState, gm: &[u32], ss: &VuState, sm: &[u32], ts: &mut VuState, tm: &mut [u32]) -> Result<(), Refusal> {
        let w = &self.w;
        // registers: each lane checked, then written
        for k in 0..32 {
            let l = (w.vf >> (k * 4)) as u8 & 15;
            for c in 0..4 {
                check(l >> c & 1 != 0, gs.vf[k][c], ss.vf[k][c], ts.vf[k][c])?;
            }
        }
        for k in 0..16 {
            check(w.vi >> k & 1 != 0, gs.vi[k], ss.vi[k], ts.vi[k])?;
        }
        let mv = |s: &VuState| [s.acc[0], s.acc[1], s.acc[2], s.acc[3], s.q, s.p, s.i, s.mac, s.clip, s.status];
        let (g, s, t) = (mv(gs), mv(ss), mv(ts));
        for b in 0..10 {
            check(w.m >> b & 1 != 0, g[b], s[b], t[b])?;
        }
        for (q, &m) in self.wr.iter().enumerate() {
            for c in 0..4 {
                let i = q * 4 + c;
                check(m >> c & 1 != 0, gm[i], sm[i], tm[i])?;
            }
        }
        for k in 0..32 {
            let l = (w.vf >> (k * 4)) as u8 & 15;
            for c in 0..4 {
                if l >> c & 1 != 0 {
                    ts.vf[k][c] = ss.vf[k][c];
                }
            }
        }
        for k in 0..16 {
            if w.vi >> k & 1 != 0 {
                ts.vi[k] = ss.vi[k];
            }
        }
        let mut t = t;
        for b in 0..10 {
            if w.m >> b & 1 != 0 {
                t[b] = s[b];
            }
        }
        [
            ts.acc[0], ts.acc[1], ts.acc[2], ts.acc[3], ts.q, ts.p, ts.i, ts.mac, ts.clip, ts.status,
        ] = t;
        ts.tpc = ss.tpc;
        for (q, &m) in self.wr.iter().enumerate() {
            if m != 0 {
                for c in 0..4 {
                    if m >> c & 1 != 0 {
                        tm[q * 4 + c] = sm[q * 4 + c];
                    }
                }
            }
        }
        Ok(())
    }
}

/// The single registers in `m` that differ between two states.
fn misc(a: &VuState, b: &VuState, m: u16) -> u16 {
    let mut d = 0;
    for c in 0..4 {
        if a.acc[c] != b.acc[c] {
            d |= 1 << c;
        }
    }
    for (bit, x, y) in [
        (R_Q, a.q, b.q),
        (R_P, a.p, b.p),
        (R_I, a.i, b.i),
        (R_MAC, a.mac, b.mac),
        (R_CLIP, a.clip, b.clip),
    ] {
        if x != y {
            d |= bit;
        }
    }
    d & m
}

/// One register lane or word: in the write set (`inw`) it takes the run's end unless that is the guess's
/// value where the guess and the truth differ; outside it the run must have left the guess's value.
#[inline(always)]
fn check(inw: bool, g: u32, s: u32, t: u32) -> Result<(), Refusal> {
    if inw {
        if g != t && s == g {
            return Err(Refusal::Ambiguous);
        }
    } else if s != g {
        return Err(Refusal::Unlisted);
    }
    Ok(())
}

impl Track {
    /// A word written from outside the run (VIF1 between two launches of a tracked segment), by its index.
    pub fn mwrite_word(&mut self, i: usize) {
        self.mwrite(i >> 2, 1 << (i & 3));
    }
}
