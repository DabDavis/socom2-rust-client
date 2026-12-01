//! (lane n13) A clock record's `time net` against [`net::clock`]: `netclock RUNLOG` reads a run recorded with
//! socom-port's `PLAT_NET_CLOCK` and checks that RT's arithmetic ([`net::clock::Rt`]) over the virtual clock at DME's
//! tNow reads gives each update's net-time step exactly -- `CurrentNetTime += tNow - last` (dmelocal.c's
//! `func_0061BEE8`), `tNow` = `rt_time_get_local`, the stamp less RT's base in ms. The record's lines it reads:
//! `[clock] F cop0 N ns L prev P` (RT's first read, and each read a second or more after the one before: the gaps
//! where 32-bit Count differences can lose wraps), `[clock] F rtbase 0 .. l L` (rt_time_initialize's base read) and
//! `[clock] F net T .. g G` (each NetGetTime: the net time, the clock at the update's tNow read). An update whose step
//! differs is one where DME set the time itself (JoinAccept's `NetResetTime`, a ping's from the session master):
//! listed. `[clock] F update NOW .. n K NS:V ..` (each NetUpdate's local reads, the clock at each and the time RT
//! answered): every answer recomputed, and which read was the update's tNow (`data_006511C0` = NOW).
use net::clock::{NetTime, Rt, cop0_count};

enum Ev {
    Read(i64),
    Base(i64),
    Up(u32, i64, i64),
    /// A NetUpdate: its tNow, its local reads (clock, answer).
    Update(u32, u32, Vec<(i64, u32)>),
}

fn main() {
    let path = std::env::args().nth(1).expect("netclock RUNLOG");
    let text = String::from_utf8_lossy(&std::fs::read(&path).expect("the record")).into_owned();
    let mut evs: Vec<Ev> = Vec::new();
    for l in text.lines() {
        let Some(r) = l.strip_prefix("[clock] ") else { continue };
        let w: Vec<&str> = r.split(' ').collect();
        let val = |k: &str| w.iter().position(|x| *x == k).and_then(|i| w.get(i + 1)).and_then(|x| x.parse::<i64>().ok());
        match w.get(1) {
            Some(&"cop0") => {
                if w[2] != "1" {
                    evs.push(Ev::Read(val("prev").unwrap()));
                }
                evs.push(Ev::Read(val("ns").unwrap()));
            }
            Some(&"rtbase") => evs.push(Ev::Base(val("l").unwrap())),
            Some(&"update") => {
                let k = w.iter().position(|x| *x == "n").unwrap();
                let reads = w[k + 2..].iter().filter_map(|p| p.split_once(':')).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).collect();
                evs.push(Ev::Update(w[0].parse().unwrap(), w[2].parse().unwrap(), reads));
            }
            Some(&"net") => evs.push(Ev::Up(w[0].parse().unwrap(), w[2].parse().unwrap(), val("g").unwrap_or(0))),
            _ => {}
        }
    }
    let mut rt: Option<Rt> = None;
    let mut last: Option<(i64, u32)> = None;
    let (mut n, mut same, mut diff) = (0, 0, 0);
    let mut tnow: Option<u32> = None;
    // the net time itself: DME's clock over RT's (NetTime), set to the record's where DME set it
    let (mut nt, mut abs_same, mut abs_set) = (NetTime::default(), 0, 0);
    let (mut reads, mut reads_same, mut at) = (0, 0, std::collections::BTreeMap::<String, usize>::new());
    for e in evs {
        match e {
            Ev::Read(ns) => match rt.as_mut() {
                None => rt = Some(Rt::new(cop0_count(ns))),
                Some(r) => {
                    r.update(cop0_count(ns));
                }
            },
            Ev::Base(ns) => rt.as_mut().expect("RT's first read before its base").set_base(cop0_count(ns)),
            Ev::Update(f, now, rs) => {
                let r = rt.as_mut().expect("RT's base before an update");
                let mut which = vec![];
                for (i, (ns, v)) in rs.iter().enumerate() {
                    reads += 1;
                    if r.local(cop0_count(*ns)) == Some(*v) {
                        reads_same += 1;
                    } else if reads - reads_same <= 10 {
                        println!("field {f}: local read {i} at {ns} answered {v}, RT's arithmetic {:?}", r.local(cop0_count(*ns)));
                    }
                    if *v == now {
                        which.push(i);
                    }
                }
                *at.entry(format!("{} reads, tNow read {:?}", rs.len(), which)).or_default() += 1;
                tnow = Some(now);
                nt.update(now);
            }
            Ev::Up(f, t, g) => {
                n += 1;
                // the update's tNow (its `update` line) when traced, else the update's last local read
                let local = tnow.take().or_else(|| rt.as_mut().and_then(|r| r.local(cop0_count(g)))).expect("RT's base before an update");
                if let Some((t0, l0)) = last {
                    let (want, got) = ((t - t0) as i32, local.wrapping_sub(l0) as i32);
                    if want == got {
                        same += 1;
                    } else {
                        diff += 1;
                        if diff <= 30 {
                            println!("field {f}: net time stepped {want}, RT's local time {got} (DME's own: {:+})", want - got);
                        }
                    }
                }
                last = Some((t, local));
                if nt.current as i64 == t {
                    abs_same += 1;
                } else {
                    abs_set += 1;
                    nt.reset(t as i32);
                }
            }
        }
    }
    println!("netclock: {n} updates, {same} steps are RT's local time exactly, {diff} not");
    println!("netclock: net time from RT's clock: {abs_same} updates equal the record's, {abs_set} set by DME (taken)");
    println!("netclock: {reads} local reads in NetUpdates, {reads_same} answered as RT's arithmetic gives");
    for (k, v) in at {
        println!("  {v:6} updates: {k}");
    }
}
