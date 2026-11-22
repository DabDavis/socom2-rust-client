//! Lane ai19: is CTarget::GetRange the own target's vector's length? Each `[ai] <id> Aw` line's `ds <m_distSq> <m_dist>`
//! against the same tick's `At` line's `tga tg` vector (printed after it): `rangecheck DIR`.
use std::io::BufRead;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = gamez::runlog::open(format!("{}/run.log", a[1])).unwrap();
    let mut pend: std::collections::HashMap<String, (f32, f32)> = Default::default();
    let (mut n, mut sq, mut len) = (0, 0, 0);
    for l in f.split(b'\n').map_while(Result::ok) {
        if !l.starts_with(b"[ai] ") {
            continue;
        }
        let s = String::from_utf8_lossy(&l).into_owned();
        let t: Vec<&str> = s.split(' ').collect();
        let after = |k: &str| t.iter().position(|x| *x == k).map(|i| &t[i + 1..]);
        match t[2] {
            "Aw" => {
                let d = after("ds").unwrap();
                pend.insert(t[1].into(), (sim::record::hexf(d[0]).unwrap(), sim::record::hexf(d[1]).unwrap()));
            }
            "At" => {
                if let Some((ds, d)) = pend.remove(t[1]) {
                    let g = sim::target::Tg::parse(after("tga").unwrap()[1..].as_ref()).unwrap();
                    let v = g.vec;
                    let dot = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
                    n += 1;
                    sq += (dot.to_bits() == ds.to_bits()) as usize;
                    len += (dot.sqrt().to_bits() == d.to_bits() || d == 0.0) as usize;
                    if n < 4 {
                        println!("ds {ds} vec.vec {dot} d {d} |vec| {}", dot.sqrt());
                    }
                }
            }
            _ => {}
        }
    }
    println!("{n} Aw ticks: m_distSq == vec.vec {sq}, m_dist == |vec| (or uncached 0) {len}");
}
