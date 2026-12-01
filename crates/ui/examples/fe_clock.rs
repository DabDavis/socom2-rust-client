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
        net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
    };
    let mut d = Driver::keyed(&log, &std::fs::read_to_string(cen).expect("the census"), key.as_ref()).expect("a clock record");
    let id = if log.lines().any(|l| l.starts_with("[net] lan: instance 0 ")) { 0 } else { 1 };
    d.seed_word = 0x9E37_79B9u32.wrapping_mul(id + 1);
    d.tod = (1_068_508_800u64 % 86_400) as u32;
    let mut p = Probe { last: 0, d, field: 0 };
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
    let seed = p.d.seed.clone().unwrap_or_default();
    println!("  DME's seed from the clock: {}", seed.iter().take(12).map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" "));
    let mut mt = net::mt::Mt::from_array(&seed);
    println!("  its first draws: {}", (0..19).map(|_| format!("{:08x}", mt.draw())).collect::<Vec<_>>().join(" "));
}
