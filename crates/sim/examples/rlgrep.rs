//! Prints a record's lines holding every one of the patterns (through `gamez::runlog`): `rlgrep FILE MAX PAT...`.
use std::io::BufRead;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let max: usize = a[2].parse().unwrap();
    let f = gamez::runlog::open(&a[1]).unwrap();
    let mut n = 0;
    for l in f.split(b'\n').map_while(Result::ok) {
        let l = String::from_utf8_lossy(&l);
        if a[3..].iter().all(|p| l.contains(p.as_str())) {
            println!("{}", &l[..l.len().min(260)]);
            n += 1;
            if n >= max {
                break;
            }
        }
    }
}
