//! (lane n14) The read census as state: where each DME update's tNow falls on the port's virtual clock
//! ([`crate::clock`]), from what the main thread did between two updates -- the frames' vertical blanks and timer
//! reads, the scheduler's tasks, RT's and DME's clock reads -- so that `time net` and RT's stamps are made, not read
//! off a record.
//!
//! Between two tNows (the SECOND of NetUpdate's `rt_time_get_local` reads, `func_0061BEE8`'s `tNow`) the clock moves
//! by [`FIELD_NS`] a vertical blank, [`SPIN_NS`] a `z_ee_spin_wait` turn and [`READ_NS`] a main-thread read of an EE
//! timer or COP0 Count. Measured on lane n13's clock records (socom-port `PLAT_NET_CLOCK=2`, n7's quiet pair: lane
//! n14's `census.py` names every read's site), the reads of a lobby update and the frame after it are:
//! - **the update** (`func_0061BEE8`, then zNetUpdate's `NetGetTime`): `tStart` (L1), RT's receive -- a datagram
//!   read is one `rt_comm_metric_add_data` (an `rt_time_elapsed_msecs` read) and so is a datagram DME answers at
//!   once (the info request) --, the per-update metric query (`rt_comm_metric_update`'s elapsed read, from the update
//!   that first reads a datagram), `tNow` (L2), two more local reads (L3, L4) and NetGetTime's: RT's stamp every one
//!   (COP0 Count through `rt_time_platform_update_base`). The metric update re-starts its clock (one more read) at
//!   the first check more than 1000 ms of RT's time after the last start (rt_comm.c's `> 1000`): RT's arithmetic
//!   over the clock decides it ([`Census::metric`]).
//! - **the frame** (CMenuState::Tick): `CSched_Manager::Tick` reads EE timer 0 twice a task it visits
//!   (`m_startTime`, `m_stopTime`, removed tasks too -- `ui`'s `Zanim::sched_visits`), `zVid_Swap` twice a frame (its
//!   `z_reg` timer reads), and a datagram the menus send unconnected (the LAN refresh) is one metric update.
//!
//! What is not modelled is named where it is taken ([`Census::taken`]): the boot (the intro movies'
//! `CMPEG::IdleTick` reads above all, RT's start and the first update), the blocking connect's spin, and once a
//! connection or the voice library is up their per-update and per-datagram reads (rt_udp's timers and flush, the
//! voice library's `func_0062C060`, DME's ping answers).
use crate::clock::{FIELD_NS, READ_NS, Rt, SPIN_NS, calc_diff, cop0_count};
use std::collections::BTreeMap;

/// One DME update in a clock record, as `census.py` writes it: `F TIME TNOW_NS AFTER VSYNCS SPINS src=n ..` -- the
/// update's field and net time, the clock at its tNow read and the reads from it through NetGetTime's, the vertical
/// blanks and spin turns since the update before, and the main thread's clock reads since that update's NetGetTime by
/// source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interval {
    pub field: u32,
    pub time: u32,
    pub tnow_ns: Option<i64>,
    pub after: Option<u32>,
    pub vsyncs: u32,
    pub spins: u32,
    pub reads: BTreeMap<String, u32>,
}

impl Interval {
    pub fn get(&self, k: &str) -> u32 {
        self.reads.get(k).copied().unwrap_or(0)
    }
    pub fn total(&self) -> u32 {
        self.reads.values().sum()
    }
}

/// A census file's updates.
pub fn parse(text: &str) -> Vec<Interval> {
    let mut v = Vec::new();
    for l in text.lines() {
        let w: Vec<&str> = l.split(' ').filter(|x| !x.is_empty()).collect();
        if w.len() < 6 {
            continue;
        }
        let n = |i: usize| w[i].parse::<i64>().ok();
        let (Some(field), Some(time)) = (n(0), n(1)) else { continue };
        let reads = w[6..].iter().filter_map(|x| x.split_once('=')).map(|(a, b)| (a.to_string(), b.parse().unwrap_or(0))).collect();
        v.push(Interval {
            field: field as u32,
            time: time as u32,
            tnow_ns: n(2).filter(|x| *x >= 0),
            after: n(3).filter(|x| *x >= 0).map(|x| x as u32),
            vsyncs: n(4).unwrap_or(0) as u32,
            spins: n(5).unwrap_or(0) as u32,
            reads,
        });
    }
    v
}

/// What happened between two DME updates, as the model's caller knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Between {
    /// Vertical blanks (fields that passed with a frame; DME's spin fields are not here).
    pub vsyncs: u32,
    /// Menu frames: zVid_Swap's two timer reads each.
    pub frames: u32,
    /// The scheduler's tasks visited (two timer reads each).
    pub tasks: u32,
    /// Datagrams the menus sent unconnected after the last update (the LAN refresh): a metric update each.
    pub sends: u32,
    /// Datagrams RT read in this update's receive: a metric update each.
    pub reads: u32,
    /// Datagrams DME answered at once in this update's receive (the info request): a metric update each.
    pub replies: u32,
    /// The voice library's datagrams RT read in this update (unconnected, not the lobby's; counted in `reads` too):
    /// two of its COP0 reads each (`func_0062C060` under `func_00610C20`) and one more of RT's elapsed reads.
    pub voice_reads: u32,
}

/// The model's answer for one update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The clock at tNow's read.
    pub tnow_ns: i64,
    /// RT's local time there (`tNow`, ms).
    pub local: u32,
}

/// The main thread's clock between DME updates, and RT's state over it.
#[derive(Clone, Debug)]
pub struct Census {
    /// The virtual clock at the last read the model placed.
    pub ns: i64,
    pub rt: Rt,
    /// `gMetricData.tStart`: RT's stamp at the metric's last start.
    pub metric_start: Option<(u32, u32)>,
    /// The per-update metric query runs (from the update that first reads a datagram).
    pub metric_on: bool,
    /// (lane n16) The clock at the metric's last start.
    pub metric_ns: i64,
    /// The voice library's COP0 reads an update (`func_0062C060`: 2 under `func_0062BF78` once DME's world is up --
    /// the host's NetHostPeerToPeer, the joiner's connect --, 3 with `func_00624DC0`'s once the client has joined:
    /// the host at once, the joiner after zNetJoin).
    pub voice: u32,
    /// RT's timer reads an update past the metric query (`rt_time_elapsed`: 1 while the host's endpoint listens, 4
    /// with a connection up -- rt_udp's flush gate and state-12 checks, rt_p2p's).
    pub conn: u32,
    /// Reads from the last tNow through its NetGetTime (3 in a modelled update: L3, L4 and NetGetTime's).
    pub(crate) after: u32,
    /// (lane n16) rt_udp's connection as the clock sees it ([`crate::rtconn`]), once one is up.
    pub conn_rt: Option<crate::rtconn::RtConn>,
    /// (lane n29) Peers the connection's close has made leave (rt_udp's event 6 -> rt_p2p's `pfnLeave`): the caller
    /// takes them (DME's `func_0061D7A8` event 1 -> `func_006164E0`, NetClientLeaves).
    pub left: u32,
    /// (lane n16) DME's ping requests sent and not yet answered.
    pub ping_out: u32,
    /// Reads taken from a record, by source (counts of reads).
    pub taken: BTreeMap<String, u64>,
    /// Updates made from the model alone, and taken (their reads, some or all, the record's).
    pub made: usize,
    pub taken_updates: usize,
    /// The last update was made from the model alone.
    pub last_made: bool,
}

/// RT's `rt_time_elapsed_msecs` between two stamps.
pub fn elapsed_ms(start: (u32, u32), now: (u32, u32)) -> u32 {
    let (s, u) = calc_diff(start, now);
    s.wrapping_mul(1000).wrapping_add(u / 1000)
}

impl Census {
    /// The clock at RT's base (its platform stamp started at `first`, the base taken at `base`: the boot's, a
    /// record's `[clock] cop0 1` and `rtbase` lines).
    pub fn new(first: i64, base: i64) -> Self {
        let mut rt = Rt::new(cop0_count(first));
        rt.set_base(cop0_count(base));
        Census { ns: base, rt, metric_start: None, metric_on: false, metric_ns: 0, voice: 0, conn: 0, after: 3, conn_rt: None, left: 0, ping_out: 0, last_made: false, taken: BTreeMap::new(), made: 0, taken_updates: 0 }
    }

    /// A main-thread read of a timer (no RT stamp).
    pub fn timer(&mut self, n: u32) {
        self.ns += n as i64 * READ_NS;
    }

    /// One of RT's reads: RT's stamp at it.
    pub fn rt_read(&mut self) -> (u32, u32) {
        self.ns += READ_NS;
        self.rt.update(cop0_count(self.ns))
    }

    /// (lane n29) RT's stamp at the clock's present instant, the model's own state untouched (a read the caller places
    /// there: `rt_time_start(tLastRecv)` at a connection's making, a taken update's switch read at its tNow).
    pub fn stamp_at(&self, ns: i64) -> (u32, u32) {
        self.rt.clone().update(cop0_count(ns))
    }

    /// RT's stamp at a read placed outside the model (a record's), the clock moved to it.
    pub fn rt_read_at(&mut self, ns: i64) -> (u32, u32) {
        self.ns = ns;
        self.rt.update(cop0_count(ns))
    }

    /// (lane n14) DME's seed (`func_00616820` at NetInitialize, the read after the boot's gap at `gap_ns`):
    /// `rt_time_start` there (its RT_TIME written over the `unsigned int` tNow: the seed is the stamp's seconds), then
    /// `setNewSeed_platform`'s array -- the stamp at its next read, the time string ("hh:mm:ss": the RTC's time of
    /// day `tod` seconds at RT's first string, the msecs clock's difference since, read next; the first string's
    /// msecs taken as 0, its read at RT's start), the EE timers' counts (0 on the port), the platform's word
    /// (`z_ee_seed_word`), the rest 0 (the port's).
    pub fn dme_seed(&mut self, gap_ns: i64, tod: u32, word: u32) -> Vec<u32> {
        let (secs, _) = self.rt_read_at(gap_ns);
        let stamp = self.rt_read();
        let now = self.rt_read();
        let msecs = self.rt.local_of(now).unwrap_or(0);
        let t = tod + msecs / 1000;
        let s = format!("{:02}:{:02}:{:02}", (t / 3600) % 24, (t / 60) % 60, t % 60);
        let mut b = [0u8; 12];
        b[..8].copy_from_slice(s.as_bytes());
        let mut a = vec![0u32; 64];
        a[0] = secs;
        a[1] = stamp.0;
        a[2] = stamp.1;
        for (i, w) in b.chunks(4).enumerate() {
            a[3 + i] = u32::from_le_bytes(w.try_into().unwrap());
        }
        a[10] = word;
        a
    }

    /// `rt_comm_metric_update`: its elapsed read, and the start's read when more than 1000 ms have passed.
    pub fn metric(&mut self) {
        let now = self.rt_read();
        let Some(start) = self.metric_start else { return };
        if elapsed_ms(start, now) > 1000 {
            self.metric_start = Some(self.rt_read());
            self.metric_ns = self.ns;
        }
    }

    /// The metric's start at a read placed by the caller (`rt_comm_metric_init`: the boot's).
    pub fn metric_init_at(&mut self, ns: i64) {
        let save = self.ns;
        self.metric_start = Some(self.rt_read_at(ns));
        self.metric_ns = ns;
        self.ns = save.max(ns);
    }

    /// One update from the model: the frame(s) since the last update's NetGetTime, then the update up to tNow; the
    /// model ends at NetGetTime's read (L3, L4 and its own after tNow).
    pub fn update(&mut self, b: &Between) -> Step {
        // the frame(s): the menus' sends (after the update they followed), the timer reads, the blanks
        for _ in 0..b.sends {
            self.metric();
        }
        self.timer(2 * b.tasks + 2 * b.frames);
        self.ns += b.vsyncs as i64 * FIELD_NS;
        // the update: L1, the receive, the metric query, tNow
        self.rt_read();
        for _ in 0..b.reads + b.replies {
            self.metric();
        }
        if b.reads > 0 {
            self.metric_on = true;
        }
        if self.metric_on {
            self.metric();
        }
        // the voice library's (COP0, not RT's stamp) and the connections' timers; a voice datagram read is one RT
        // elapsed read more than a lobby one
        self.timer(self.voice + 2 * b.voice_reads);
        for _ in 0..b.voice_reads {
            self.rt_read();
        }
        for _ in 0..self.conn {
            self.rt_read();
        }
        let step = self.tnow();
        self.after = 3;
        self.made += 1;
        self.last_made = true;
        step
    }

    /// tNow's read, then L3, L4 and NetGetTime's.
    fn tnow(&mut self) -> Step {
        let stamp = self.rt_read();
        let tnow_ns = self.ns;
        let local = self.rt.local_of(stamp).unwrap_or(0);
        for _ in 0..3 {
            self.rt_read();
        }
        Step { tnow_ns, local }
    }

    /// One update whose reads are (some or all) a record's: `reads` main-thread reads from the last tNow through this
    /// one, `vsyncs` blanks and `spins` spin turns between, `after` reads from tNow through NetGetTime's (rt_udp's
    /// flushes in the object pass, a ping's), the sources not modelled named in `why` (their reads counted in
    /// [`Census::taken`]). RT's stamp is updated at tNow only: the reads between are taken as not RT's (or never 14.6 s
    /// apart). `metric` the record's metric starts in the update (`rt_comm_metric_update`'s): its clock re-started at
    /// tNow's stamp (the record does not place the read; the next check is a second away).
    #[allow(clippy::too_many_arguments)]
    pub fn update_taken(&mut self, reads: i64, vsyncs: u32, spins: u32, after: u32, metric: bool, why: &[(&str, u32)]) -> Step {
        for (k, n) in why {
            *self.taken.entry((*k).to_string()).or_default() += *n as u64;
        }
        self.taken_updates += 1;
        self.last_made = false;
        // the model stands at NetGetTime's read, `after` past the last tNow
        self.ns += vsyncs as i64 * FIELD_NS + spins as i64 * SPIN_NS + (reads - 1 - self.after as i64) * READ_NS;
        // (lane n16) a blocking wait (an update spanning more than 3 fields: the joiner's connect) restarts the metric
        // each time more than 1000 ms have passed -- placed at that instant (the wait's checks are dense), not at
        // tNow: the next made restart (lane n13's joiner at 7530, a second after the connect) falls right only so
        let from = self.ns - (vsyncs as i64 * FIELD_NS + spins as i64 * SPIN_NS + (reads - 1 - self.after as i64) * READ_NS);
        let mut rt0 = self.rt.clone();
        let step = self.tnow();
        if metric {
            let long = step.tnow_ns - from > 3 * FIELD_NS;
            if long && self.metric_ns + 1_001_000_000 < step.tnow_ns {
                while self.metric_ns + 1_001_000_000 < step.tnow_ns {
                    let at = (self.metric_ns + 1_001_000_000).max(from).min(step.tnow_ns);
                    self.metric_start = Some(rt0.update(cop0_count(at)));
                    self.metric_ns = at;
                }
            } else {
                self.metric_start = Some(self.rt.update(cop0_count(step.tnow_ns)));
                self.metric_ns = step.tnow_ns;
            }
        }
        self.ns += (after as i64 - 3) * READ_NS;
        self.after = after;
        step
    }

    /// The first update, placed whole (the boot's: the intro movies' `CMPEG::IdleTick` reads, RT's start, the
    /// network's initialisation -- taken): its tNow read at `tnow_ns`.
    pub fn first(&mut self, tnow_ns: i64) -> Step {
        *self.taken.entry("boot".into()).or_default() += 1;
        self.taken_updates += 1;
        self.last_made = false;
        self.ns = tnow_ns - READ_NS;
        self.tnow()
    }
}

impl Rt {
    /// `rt_time_get_local` from a stamp already taken (the stamp less the base, in ms).
    pub fn local_of(&self, now: (u32, u32)) -> Option<u32> {
        let (s, u) = calc_diff(self.base()?, now);
        Some(s.wrapping_mul(1000).wrapping_add(u / 1000))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobby_update() {
        // a lobby update: the frame's 2 tasks and zVid_Swap's pair, two blanks, L1 then tNow -- the 12 reads and two
        // fields of n7's quiet joiner at field 7232
        let mut c = Census::new(0, 2000);
        c.ns = 120_700_500_590;
        c.rt = Rt::new(0);
        c.rt.set_base(0);
        let s = c.update(&Between { vsyncs: 2, frames: 1, tasks: 2, ..Default::default() });
        assert_eq!(s.tnow_ns, 120_700_500_590 + 2 * FIELD_NS + (4 + 2 + 2) * READ_NS);
        assert_eq!(c.ns, s.tnow_ns + 3 * READ_NS);
    }

    #[test]
    fn census_line() {
        let v = parse("3700 3448 61786084100 3 2 0 rt_local=5 sched=6 zvid=2\n");
        assert_eq!(v[0].field, 3700);
        assert_eq!(v[0].tnow_ns, Some(61_786_084_100));
        assert_eq!(v[0].get("sched"), 6);
        assert_eq!(v[0].total(), 13);
    }
}
