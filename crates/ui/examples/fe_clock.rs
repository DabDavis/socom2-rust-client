//! (lane n14) The read census held offline: `fe_clock RECORD CENSUS` replays a LAN clock record's front end (as
//! `vlan_join` does, the record's datagrams in place of a live port), hands `ui::netclock::Driver` each frame's
//! scheduler visits from the Rust front end, and reports how each update's net time was come by -- made from the
//! model, taken (CENSUS: lane n14's census.py over the same record, `PLAT_NET_CLOCK=2`, by name), set by DME -- and
//! whether every made tNow is the record's. (lane n16) `FE_CLOCK_TAKEN=1` lists the taken updates and why.
use ui::fe::record::{Frame, parse};
use ui::netclock::Driver;

struct Probe {
    last: u64,
    d: Driver,
    field: u32,
}

impl ui::replay::Live for Probe {
    fn before(&mut self, i: usize, frames: &[Frame]) -> Frame {
        self.field = frames[i].field;
        frames[i].clone()
    }
    fn after(&mut self, _i: usize, _frames: &[Frame], _sent: &[ui::lan::LanSend], _in_update: usize) {}
    fn reads(&mut self, i: usize, v: u64) {
        let _ = i;
        self.d.frame(self.field, v - self.last);
        self.last = v;
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (rec, cen) = (&a[1], &a[2]);
    let log = String::from_utf8_lossy(&gamez::runlog::read(rec).expect("the record")).into_owned();
    let frames = parse(&log);
    // the record's instance's seed word and the RTC's time of day (lan_record.sh's PLAT_CLOCK, 1068508800: midnight)
    let fe = ui::fe::Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    let key = {
        let mut disc = oracle::disc().expect("the disc");
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
        let read = |va: u32, n: usize| ovl.zsealetc.at(va, n).map(|s| s.to_vec());
        (net::crypt::KeyPair::software(read), net::lint::Tables::read(read))
    };
    let (key, tables) = key;
    let mut d = Driver::keyed(&log, &std::fs::read_to_string(cen).expect("the census"), key.as_ref()).expect("a clock record");
    let id = if log.lines().any(|l| l.starts_with("[net] lan: instance 0 ")) { 0 } else { 1 };
    d.seed_word = 0x9E37_79B9u32.wrapping_mul(id + 1);
    d.tod = (1_068_508_800u64 % 86_400) as u32;
    let mut p = Probe { last: 0, d, field: 0 };
    let sw = key.clone();
    let r = ui::replay::run_live(fe, &frames, "dlgIntroScreen.rdr", usize::MAX, false, key, Some(&mut p)).expect("the boot screen");
    eprintln!("fe_clock: the front end {} of {} frames held", r.frames_same, r.frames);
    p.d.upto(u32::MAX);
    let (made, taken, dme) = p.d.counts();
    println!("fe_clock: {} updates in the front end: net time made {made}, taken {taken}, set by DME {dme}; made tNow not the record's: {}", made + taken + dme, p.d.wrong.len());
    for w in p.d.wrong.iter().take(10) {
        println!("  {w}");
    }
    println!("  connected updates made: sends placed as the record's clock {}, otherwise {}", p.d.sends_placed.0, p.d.sends_placed.1);
    for w in &p.d.conn_differ {
        println!("  {w}");
    }
    println!("  taken: updates with each source {:?}", p.d.why);
    if std::env::var_os("FE_CLOCK_TAKEN").is_some() {
        for (f, w) in &p.d.taken_at {
            println!("  taken at {f}: {}", w.join(" "));
        }
    }
    println!("  reads taken by source {:?}", p.d.census().taken);
    // (lane n17) the send side over the record with RT's flush the model's where it made the update (`Resend`): the
    // datagrams against the record's (field, bytes)
    let events: Vec<net::record::Event> = log.lines().filter_map(net::record::event).collect();
    let (mut outs, mut ins) = (std::collections::VecDeque::new(), std::collections::VecDeque::new());
    for e in &events {
        if let net::record::Event::Datagram(l) = e {
            if l.dir == net::record::Dir::Out { outs.push_back(l.clone()) } else { ins.push_back(l.clone()) }
        }
    }
    let rec: Vec<(u32, Vec<u8>)> = outs.iter().map(|l: &net::record::Line| (l.field, l.bytes.clone())).collect();
    let mut s = net::send::Sender::new(sw.expect("the software key"));
    s.wire = Some(vec![]);
    s.rsa_public = tables.as_ref().map(|t| net::lint::boot_pair(t, (1_068_508_800u64 % 86_400) as u32, 0x9E37_79B9u32.wrapping_mul(id + 1)).0);
    let mut rs = ui::netclock::Resend::new(&events);
    let all: Vec<net::rtconn::Sent> = p.d.flushes.values().flatten().copied().collect();
    println!("  the model's sends: before tNow {}, after it before the object pass {}, in it {}", all.iter().filter(|x| x.pre).count(), all.iter().filter(|x| !x.pre && x.post == 0).count(), all.iter().filter(|x| x.post > 0).count());

    for (e, t) in net::send::timed(&events) {
        s.gate_model = p.d.flushes.contains_key(&e.field());
        for (e, t) in rs.feed(&p.d, &e, t) {
            s.event(&e, &mut outs, &mut ins, t);
        }
    }
    let mut wire: Vec<(u32, Vec<u8>)> = s.wire.take().unwrap().into_iter().map(|w| (w.line.field, w.bytes)).collect();
    wire.sort_by_key(|w| w.0);
    let same = wire.iter().zip(&rec).take_while(|(a, b)| a == b).count();
    println!("  the send side's records made: {:?}; taken {:?}", s.report.made, s.report.taken);
    println!(
        "  the send side with the model's flush: {} record sends dropped, {} placed; {} sent, {} at the record's field; {} divergences; wire {} / the record's {}: {same} equal (field, bytes) in order",
        rs.dropped, rs.placed, s.report.flush.0, s.report.flush.1, s.report.divergences.len(), wire.len(), rec.len()
    );
    for x in s.report.flush_differ.iter().chain(s.report.divergences.iter().take(4)) {
        println!("    {x}");
    }
    if let (Some(a), Some(b)) = (wire.get(same), rec.get(same)) {
        println!("    first differs: made at {} {} bytes, the record's at {} {} bytes", a.0, a.1.len(), b.0, b.1.len());
    }
    let seed = p.d.seed.clone().unwrap_or_default();
    println!("  DME's seed from the clock: {}", seed.iter().take(12).map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" "));
    let mut mt = net::mt::Mt::from_array(&seed);
    println!("  its first draws: {}", (0..19).map(|_| format!("{:08x}", mt.draw())).collect::<Vec<_>>().join(" "));
}
