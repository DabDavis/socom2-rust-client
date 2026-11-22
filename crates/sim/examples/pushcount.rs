//! Counts the AI stack pushes (`[ai] <id> P + <kind> ...`) by kind and answer over records: `pushcount DIR...`.
use std::io::BufRead;
fn main() {
    for d in std::env::args().skip(1) {
        let mut n = std::collections::BTreeMap::<(i32, String), usize>::new();
        let mut ys = 0;
        let f = match gamez::runlog::open(format!("{d}/run.log")) { Ok(f) => f, Err(e) => { println!("{d}: {e}"); continue } };
        for l in f.split(b'\n').map_while(Result::ok) {
            let l = String::from_utf8_lossy(&l).into_owned();
            if std::env::var_os("PEEK").is_some() && l.contains("[ai]") && l.contains(" P ") { println!("{}", &l[..l.len().min(200)]); }
            if !l.starts_with("[ai] ") {
                continue;
            }
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.get(2) == Some(&"Y") {
                ys += 1;
            }
            if t.get(2) == Some(&"P") && t.get(3) == Some(&"+") {
                let k: i32 = t.get(4).and_then(|x| x.parse().ok()).unwrap_or(-1);
                let r = t.iter().position(|x| *x == "r").and_then(|i| t.get(i + 1)).unwrap_or(&"?").to_string();
                *n.entry((k, r)).or_default() += 1;
            }
        }
        println!("{d}: Y {ys} pushes {n:?}");
    }
}
