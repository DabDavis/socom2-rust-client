//! (lane n14) DME's net time from the front end's own frames: `net::census` driven update by update. The model
//! makes each update's tNow from what this side knows -- the frames' fields and the scheduler's tasks visited
//! (`Zanim::sched_visits`, given per frame), zVid_Swap's pair a frame, RT's reads and metric, the datagrams RT read
//! and sent (the record's `call` lines: in lockstep they are the live port's instants too), the voice library's and
//! the connections' per-update reads from DME's milestones -- and `net::clock::NetTime` the net time over it.
//!
//! Taken from a clock record (socom-port `PLAT_NET_CLOCK=2`, lane n14's census.py: `CENSUS`), each by name: the boot
//! (RT's start and base, the read after the boot's 61 s gap, the first update -- the intro movies' `CMPEG::IdleTick`
//! reads), an update with reads the model does not make (rt_udp's flush/receive/acks of connected datagrams, DME's
//! ping answers, a blocking wait's spin, the voice library's rarer paths), and the net time DME sets itself
//! (JoinAccept's, the session master's ping re-bases).
use net::census::{Between, Census, Interval};
use net::clock::{FIELD_NS, NetTime, READ_NS, SPIN_NS};
use std::collections::{BTreeMap, VecDeque};

/// The census sources the model makes; any other in an update's census makes it taken.
pub const MODELLED: [&str; 8] = ["rt_local", "rt_elapsed", "rt_metric", "sched", "zvid", "voice", "voice_dc0", "voice_c20"];

/// RT's datagrams and DME's milestones in one update's interval (between two `time net` lines).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ev {
    pub lobby_reads: u32,
    pub voice_reads: u32,
    pub conn_reads: u32,
    pub unc_sends: u32,
    pub conn_sends: u32,
    pub spin_fields: u32,
    pub host_connect: bool,
}

/// The LAN lobby's unconnected datagrams (refresh, server response, info request, game info).
fn lobby(b: &[u8]) -> bool {
    b.len() >= 14 && matches!((b[12], b[13]), (0, 0x13) | (0, 0x14) | (2, 0x1a) | (2, 0x1b))
}

/// A record's RT events per update interval, and its boot lines (RT's first read, its base, the read after the
/// boot's gap).
pub fn events(log: &str) -> (Vec<Ev>, Option<(i64, i64, i64)>) {
    let (mut first, mut base, mut gap) = (None, None, None);
    let mut ev = vec![Ev::default()];
    let mut queue: VecDeque<Vec<u8>> = VecDeque::new();
    // an `rt_comm_send_to` call is the next `out` line's datagram (which prints a field later)
    let mut outs: VecDeque<Vec<u8>> =
        log.lines().filter_map(net::record::datagram).filter(|d| d.dir == net::record::Dir::Out).map(|d| d.bytes).collect();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[clock] ") {
            let w: Vec<&str> = r.split(' ').collect();
            let v = |key: &str| w.iter().position(|x| *x == key).and_then(|i| w.get(i + 1)).and_then(|x| x.parse::<i64>().ok());
            match w.get(1) {
                Some(&"cop0") if w[2] == "1" => first = v("ns"),
                Some(&"cop0") if first.is_some() && gap.is_none() => gap = v("ns"),
                Some(&"rtbase") => base = v("l"),
                _ => {}
            }
            continue;
        }
        let Some(r) = l.strip_prefix("[net] ") else { continue };
        let (f, rest) = r.split_once(' ').unwrap_or(("", ""));
        if f.parse::<u32>().is_err() {
            continue;
        }
        let e = ev.last_mut().unwrap();
        if rest.starts_with("time net ") {
            ev.push(Ev::default());
        } else if let Some(d) = net::record::datagram(l) {
            if d.dir == net::record::Dir::In {
                queue.push_back(d.bytes);
            }
        } else if rest.starts_with("call rt_comm_send_to(") {
            match outs.pop_front() {
                Some(b) if b.len() >= 8 && b[4..8] == [0, 0, 0, 0] => e.unc_sends += 1,
                _ => e.conn_sends += 1,
            }
        } else if let Some(x) = rest.strip_prefix("call sceBInetRecvFrom(") {
            if x.split("-> ").nth(1).and_then(|y| y.split(' ').next()).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0) > 0 {
                let Some(b) = queue.pop_front() else { continue };
                if b.len() >= 8 && b[4..8] != [0, 0, 0, 0] {
                    e.conn_reads += 1;
                } else if lobby(&b) {
                    e.lobby_reads += 1;
                } else {
                    e.voice_reads += 1;
                }
            }
        } else if rest == "spin field" {
            e.spin_fields += 1;
        } else if rest.contains("NetHostPeerToPeer") {
            e.host_connect = true;
        }
    }
    (ev, first.zip(base).zip(gap).map(|((a, b), c)| (a, b, c)))
}

/// How an update's net time was come by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// tNow from the model, the net time NetTime's over it.
    Made,
    /// tNow from the record (some of its reads not modelled), the net time NetTime's over it.
    Taken,
    /// Set by DME itself (JoinAccept, a ping re-base): the record's.
    DmeSet,
}

/// The model run update by update as the frames come.
pub struct Driver {
    census: Vec<Interval>,
    ev: Vec<Ev>,
    boot: (i64, i64, i64),
    c: Option<Census>,
    nt: NetTime,
    next: usize,
    /// Each frame's field and tasks visited.
    frames: Vec<(u32, u64)>,
    /// Each update's net time by field, and how.
    pub times: BTreeMap<u32, (u32, How)>,
    /// Updates whose made tNow is not the record's (the model wrong: counted, the made value kept).
    pub wrong: Vec<String>,
    /// Taken updates by the source that made them so.
    pub why: BTreeMap<String, u64>,
    /// (lane n14) DME's seed array (`func_00616820`'s `setNewSeed`), made at the first update.
    pub seed: Option<Vec<u32>>,
    /// The RTC's time of day at RT's start (seconds: the port's `PLAT_CLOCK` modulo a day) and the platform's seed
    /// word (`z_ee_seed_word`: `0x9E3779B9 * (PLAT_NET_ID + 1)`).
    pub tod: u32,
    pub seed_word: u32,
    /// (lane n15) RT's reads as the harness made them (each datagram at the first update at or after its arrival),
    /// by field: lobby, voice, connected. Through `reads_through` an update's read counts are these, not the record's
    /// `call sceBInetRecvFrom` lines (which become the comparison: `reads_differ`).
    reads: BTreeMap<u32, (u32, u32, u32)>,
    pub reads_through: u32,
    pub reads_differ: Vec<String>,
}

impl Driver {
    /// From a clock record and its census.
    pub fn new(log: &str, census: &str) -> Option<Self> {
        let (ev, boot) = events(log);
        Some(Driver {
            census: net::census::parse(census),
            ev,
            boot: boot?,
            c: None,
            nt: NetTime::default(),
            next: 0,
            frames: Vec::new(),
            times: BTreeMap::new(),
            wrong: Vec::new(),
            why: BTreeMap::new(),
            seed: None,
            tod: 0,
            seed_word: 0,
            reads: BTreeMap::new(),
            reads_through: 0,
            reads_differ: Vec::new(),
        })
    }

    /// A frame ran: its field and the tasks its scheduler visited.
    pub fn frame(&mut self, field: u32, tasks: u64) {
        self.frames.push((field, tasks));
    }

    /// (lane n15) RT read one datagram (`bytes`) in the update at `field`.
    pub fn read(&mut self, field: u32, bytes: &[u8]) {
        let r = self.reads.entry(field).or_default();
        if bytes.len() >= 8 && bytes[4..8] != [0, 0, 0, 0] {
            r.2 += 1;
        } else if lobby(bytes) {
            r.0 += 1;
        } else {
            r.1 += 1;
        }
    }

    /// The update `i`'s RT events: the record's, its reads the harness's through `reads_through`.
    fn ev_at(&mut self, i: usize) -> Ev {
        let mut e = self.ev.get(i).copied().unwrap_or_default();
        let (Some(pv), Some(iv)) = (i.checked_sub(1).and_then(|j| self.census.get(j)), self.census.get(i)) else { return e };
        if iv.field > self.reads_through {
            return e;
        }
        let (mut l, mut v, mut c) = (0, 0, 0);
        for (_, r) in self.reads.range(pv.field + 1..=iv.field) {
            (l, v, c) = (l + r.0, v + r.1, c + r.2);
        }
        if (l, v, c) != (e.lobby_reads, e.voice_reads, e.conn_reads) && self.reads_differ.len() < 8 {
            self.reads_differ.push(format!(
                "update at {}: reads made (lobby, voice, connected) {:?}, the record's {:?}",
                iv.field,
                (l, v, c),
                (e.lobby_reads, e.voice_reads, e.conn_reads)
            ));
        }
        (e.lobby_reads, e.voice_reads, e.conn_reads) = (l, v, c);
        e
    }

    pub fn census(&self) -> &Census {
        self.c.as_ref().expect("an update run")
    }

    /// Every update through `field` whose frames have all run.
    pub fn upto(&mut self, field: u32) {
        let last = self.frames.last().map_or(0, |f| f.0);
        while self.next < self.census.len() && self.census[self.next].field <= field.min(last) {
            self.step();
        }
    }

    fn step(&mut self) {
        let i = self.next;
        self.next += 1;
        let iv = self.census[i].clone();
        let e = self.ev_at(i);
        let step = match i.checked_sub(1).map(|j| self.census[j].clone()) {
            None => {
                let (first, base, gap) = self.boot;
                let mut c = Census::new(first, base);
                // DME's seed at the read after the boot's gap (rt_mt's third: the connection's random words)
                self.seed = Some(c.dme_seed(gap, self.tod, self.seed_word));
                // rt_comm_metric_init: in the gap read's frame, a few reads after it (the seed's, DME's starts); its
                // second is a second away from any boundary the records test
                c.metric_init_at(gap + 3 * READ_NS);
                let s = c.first(iv.tnow_ns.expect("the first tNow"));
                self.c = Some(c);
                s
            }
            Some(pv) => {
                let tasks: u64 = self.frames.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).map(|x| x.1).sum();
                let nframes = self.frames.iter().filter(|(f, _)| pv.field < *f && *f <= iv.field).count() as u32;
                let c = self.c.as_mut().unwrap();
                // the menus' unconnected sends come after the update before; a lobby read answered at once (a server
                // response's info request, a refresh's server response) is DME's, in the update
                let replies = e.unc_sends.min(e.lobby_reads);
                let b = Between {
                    vsyncs: iv.field - pv.field,
                    frames: nframes,
                    tasks: tasks as u32,
                    sends: e.unc_sends - replies,
                    reads: e.lobby_reads + e.voice_reads,
                    replies,
                    voice_reads: e.voice_reads,
                };
                let mut other: Vec<(String, u32)> =
                    iv.reads.iter().filter(|(k, _)| !MODELLED.contains(&k.as_str())).map(|(k, v)| (k.clone(), *v)).collect();
                // a modelled source with more (or fewer) reads than the model's paths make: a path not modelled
                // (a retransmission timer's, the voice library's rarer ones), taken by the source's name
                let on = c.metric_on || b.reads > 0;
                let expect = [
                    ("rt_elapsed", b.sends + b.reads + b.replies + b.voice_reads + on as u32 + c.conn),
                    ("rt_local", 5),
                    ("voice_c20", 2 * b.voice_reads),
                    ("zvid", 2 * b.frames),
                    ("sched", 2 * b.tasks),
                ];
                for (k, n) in expect {
                    if iv.get(k) != n {
                        other.push((format!("{k} beyond the model"), iv.get(k).abs_diff(n)));
                    }
                }
                if e.conn_reads + e.conn_sends > 0 {
                    other.push(("connected datagrams (rt_udp's flush, receive, acks)".into(), e.conn_reads + e.conn_sends));
                }
                if e.spin_fields > 0 || iv.vsyncs != b.vsyncs {
                    other.push(("DME's blocking wait (connect, join)".into(), e.spin_fields));
                }
                if other.is_empty() && iv.spins == 0 {
                    let s = c.update(&b);
                    if Some(s.tnow_ns) != iv.tnow_ns {
                        self.wrong.push(format!(
                            "field {}: made tNow {} ({:+} us from the record's)",
                            iv.field,
                            s.tnow_ns,
                            (s.tnow_ns - iv.tnow_ns.unwrap_or(0)) / READ_NS
                        ));
                    }
                    s
                } else {
                    for (k, _) in &other {
                        *self.why.entry(k.clone()).or_default() += 1;
                    }
                    let r = (iv.tnow_ns.unwrap() - pv.tnow_ns.unwrap() - iv.vsyncs as i64 * FIELD_NS - iv.spins as i64 * SPIN_NS) / READ_NS;
                    let why: Vec<(&str, u32)> = other.iter().map(|(k, v)| (k.as_str(), *v)).collect();
                    c.update_taken(r, iv.vsyncs, iv.spins, iv.after.unwrap_or(3), iv.get("rt_metric") > 0, &why)
                }
            }
        };
        let made = self.c.as_ref().unwrap().last_made;
        self.nt.update(step.local);
        let how = if self.nt.current as u32 != iv.time {
            // DME's own: JoinAccept's NetResetTime, the master's ping re-base
            self.nt.reset(iv.time as i32);
            How::DmeSet
        } else if made {
            How::Made
        } else {
            How::Taken
        };
        self.times.insert(iv.field, (self.nt.current as u32, how));
        // DME's milestones take effect from the next update: the host's NetHostPeerToPeer (the voice library up and
        // joined, the endpoint's timer), a connection's first datagram read (rt_udp's timers), the joiner's connect
        // and join (a blocking wait's spin fields; one can run into the next update's interval)
        let c = self.c.as_mut().unwrap();
        if e.host_connect {
            (c.voice, c.conn) = (3, 1);
        }
        if e.conn_reads > 0 && c.conn == 1 {
            c.conn = 4;
        }
        let episode = e.spin_fields > 0 && i > 0 && self.ev.get(i - 1).is_none_or(|p| p.spin_fields == 0);
        if episode {
            if c.voice == 0 {
                (c.voice, c.conn) = (2, 4);
            } else {
                c.voice = 3;
            }
        }
    }

    /// The net time of the update at `field`, and how it was come by.
    pub fn time(&self, field: u32) -> Option<(u32, How)> {
        self.times.get(&field).copied()
    }

    /// Counts: made, taken, set by DME.
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |h: How| self.times.values().filter(|x| x.1 == h).count();
        (n(How::Made), n(How::Taken), n(How::DmeSet))
    }
}
