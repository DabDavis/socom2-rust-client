//! Print a record's lines [from, to) (lane ai18: reading a run.log through gamez::runlog). `linepeek DIR FROM TO [GREP]`
use std::io::BufRead;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = gamez::runlog::open(format!("{}/run.log", a[1])).unwrap();
    let (from, to): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    for (i, l) in f.split(b'\n').enumerate().skip(from).take(to - from) {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        if a.get(4).is_none_or(|g| l.contains(g.as_str())) {
            println!("{i}: {}", &l[..l.len().min(700)]);
        }
    }
}
