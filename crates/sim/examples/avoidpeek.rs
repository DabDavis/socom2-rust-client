//! Prints the AI lines around each push of a kind (`[ai] <id> P + <kind>`): `avoidpeek KIND BEFORE AFTER DIR...`.
use std::io::BufRead;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (kind, before, after): (String, usize, usize) = (a[1].clone(), a[2].parse().unwrap(), a[3].parse().unwrap());
    for d in &a[4..] {
        println!("== {d}");
        let f = gamez::runlog::open(format!("{d}/run.log")).unwrap();
        let mut ring: std::collections::VecDeque<String> = Default::default();
        let mut left = 0usize;
        let mut who = String::new();
        for l in f.split(b'\n').map_while(Result::ok) {
            let l = String::from_utf8_lossy(&l).into_owned();
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.first() == Some(&"[ai]") && t.get(2) == Some(&"P") && t.get(3) == Some(&"+") && t.get(4) == Some(&kind.as_str()) {
                who = t[1].to_string();
                for r in ring.drain(..) {
                    println!("{r}");
                }
                println!(">> {}", &l[..l.len().min(300)]);
                left = after;
                continue;
            }
            let mine = l.starts_with("[sim] F ") || (t.first() == Some(&"[ai]") && t.get(1) == Some(&who.as_str()));
            if left > 0 {
                if mine {
                    println!("{}", &l[..l.len().min(300)]);
                    left -= 1;
                }
            } else if t.first() == Some(&"[ai]") || l.starts_with("[sim] F ") {
                ring.push_back(l[..l.len().min(300)].to_string());
                if ring.len() > before {
                    ring.pop_front();
                }
            }
        }
    }
}
