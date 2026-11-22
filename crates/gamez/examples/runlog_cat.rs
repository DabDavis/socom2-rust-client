//! A run log to stdout through `gamez::runlog::open` (plain or compressed alike): `runlog_cat <run.log>
//! [prefix...]` prints the lines that start with any prefix given (all lines without one).
use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: runlog_cat <run.log> [prefix...]");
        std::process::exit(2);
    };
    let pre = &args[1..];
    let r = gamez::runlog::open(path).expect("the run log");
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    for l in r.split(b'\n') {
        let l = l.expect("read");
        if pre.is_empty() || pre.iter().any(|p| l.starts_with(p.as_bytes())) {
            if out.write_all(&l).and_then(|_| out.write_all(b"\n")).is_err() {
                return;
            }
        }
    }
}
