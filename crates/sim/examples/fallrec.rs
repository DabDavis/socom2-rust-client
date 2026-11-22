//! Prints the fall's groups per phase across a record's frames: `fallrec DIR FROM TO`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let log = gamez::runlog::read(format!("{}/run.log", a[1])).unwrap();
    let rec = sim::record::parse(&String::from_utf8_lossy(&log));
    let (from, to): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    for f in rec.frames.iter().filter(|f| f.n >= from && f.n <= to) {
        if std::env::var("AIM").is_ok() {
            for l in &f.aim {
                println!("{} A{} ph {} before {:?}\n  after {:?}", f.n, l.kind, l.phase, l.before, l.after);
            }
            continue;
        }
        for (k, p) in f.phases.iter().enumerate() {
            let Some(p) = p else { continue };
            let fl = p.fl.as_ref().map(|l| format!("133c {} 135c {} 1360 {} 1364 {} fac {} b9 {} b10 {} b8 {} j {} uvy {} alt {}", l.m_133c, l.m_135c, l.m_1360, l.m_1364, l.m_fac, l.bit9 as u8, l.bit10 as u8, l.landed as u8, l.jumped as u8, l.used_vel_y as u8, l.alt));
            let pp = p.pp.as_ref().map(|q| format!("pp alt {} gun {:?} b9 {} fsy {} cb {}", q.alt, q.gunner_pos, q.bit9 as u8, q.fix_skel_y as u8, q.curblend));
            let pq = p.pq.as_ref().map(|q| format!("pq land {} air {}", q.landed as u8, q.airborne as u8));
            println!("{} {} pos {:?} st {} ib {:x?} top {:?} | {:?} | {:?} | {:?}", f.n, "abcde".as_bytes()[k] as char, p.pos, p.st, p.ib, p.top.as_ref().map(|t| (t.anim_type, t.state, t.tfrac, t.flags)), fl, pp, pq);
        }
    }
}
