//! Lane ai19: prints each `[ai] <id> At` line's short form (stack, nd, r, m_770 moved, the next lines' Fp/Fr flags, push
//! lines) for one SEAL id: `gatepeek DIR ID FROM TO`.
use std::io::BufRead;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = gamez::runlog::open(format!("{}/run.log", a[1])).unwrap();
    let id = format!("[ai] {} ", a[2]);
    let (from, to): (usize, usize) = (a[3].parse().unwrap(), a[4].parse().unwrap());
    for (i, l) in f.split(b'\n').enumerate().skip(from).take(to - from) {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        if !l.starts_with(&id) { continue; }
        let t: Vec<&str> = l.split(' ').collect();
        let k = t[2];
        if k == "At" {
            let p = |w: &str| t.iter().position(|x| *x == w).unwrap();
            let st = p("st"); let n: usize = t[st+1].parse().unwrap();
            let ar = p("->");
            let co2 = t[ar..].iter().position(|x| *x=="co").unwrap()+ar;
            println!("{i}: At b {} st {:?} co {} {} -> r {} co {} nd {} tt {}..{}", t[4], &t[st+2..st+2+2*n], t[p("co")+1], t[p("co")+2], t[ar+2], t[co2+1], t.last().unwrap(), t[p("tt")+5], t[co2-1]);
        } else if k != "W" && k != "Wx" && k != "T" && k != "U" && k != "p" && k != "Fq" {
            println!("{i}: {}", &l[..l.len().min(220)]);
        }
    }
}
