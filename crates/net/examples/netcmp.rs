//! (lane n15) Two runs' `[net]` lines compared with the bytes the sender never writes masked: `cargo run --release -p
//! net --example netcmp -- A B` (each a `[net]` line file or a run.log; SOCOM_ISO for the disc). Every line but a
//! datagram must be equal as text; a datagram whose bytes differ is decoded on both sides (each file's own session)
//! and compared field by field with every `Pad` (padding, members never written) and every `Str`'s bytes past its NUL
//! (a `strcpy` into an unzeroed buffer) masked -- `Datagram::opaque`'s bytes. Why: those are the port's host stack and
//! heap words (lane n14's 7797: two ClientUpdates' pad1/pad12/name tails held host pointers), which move with the
//! host process's layout -- the same binary and mode gave them two ways (lane n15: n14's run differed from field 0's
//! `[ms] C` heap word on, before any datagram). Exits 1 on any difference not masked.

use net::rt::Session;

/// The datagram's fields as text, the never-written bytes masked.
fn masked(d: &net::rt::Datagram) -> String {
    let s = format!("{:?}", (d.flags, d.shared, d.id, d.seq, &d.seal, &d.body));
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    loop {
        let p = rest.find("Pad([");
        let t = rest.find("Str([");
        let Some(at) = [p, t].into_iter().flatten().min() else { break };
        out.push_str(&rest[..at + 5]);
        let end = at + 5 + rest[at + 5..].find("])").expect("a closed array");
        let body = &rest[at + 5..end];
        if Some(at) == t {
            // the text up to its NUL kept
            let bytes: Vec<&str> = body.split(", ").collect();
            let n = bytes.iter().position(|b| *b == "0").unwrap_or(bytes.len());
            out.push_str(&bytes[..n].join(", "));
            out.push_str(if n < bytes.len() { ", 0, ..])" } else { "])" });
        } else {
            out.push_str("..])");
        }
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    out
}

fn lines(path: &str) -> Vec<String> {
    let t = String::from_utf8_lossy(&std::fs::read(path).expect("a [net] line file")).into_owned();
    t.lines()
        .filter(|l| l.strip_prefix("[net] ").is_some_and(|r| r.split(' ').next().is_some_and(|f| f.parse::<u32>().is_ok())))
        .map(str::to_string)
        .collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (x, y) = (lines(&a[1]), lines(&a[2]));
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let key = net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec())).expect("the key pair");
    let (mut sx, mut sy) = (Session::new(key.clone()), Session::new(key));
    let (mut same, mut masked_same, mut differ) = (0usize, Vec::new(), Vec::new());
    for (lx, ly) in x.iter().zip(&y) {
        let (dx, dy) = (net::record::datagram(lx), net::record::datagram(ly));
        let (gx, gy) = (dx.as_ref().map(|l| sx.decode(l.peer(), &l.bytes)), dy.as_ref().map(|l| sy.decode(l.peer(), &l.bytes)));
        if lx == ly {
            same += 1;
            continue;
        }
        match (dx, gx, gy) {
            (Some(l), Some(Ok(p)), Some(Ok(q))) if masked(&p) == masked(&q) => masked_same.push(format!("{} {} {} bytes", l.field, l.dst, l.bytes.len())),
            _ => differ.push(format!("{lx}\n    {ly}")),
        }
    }
    if x.len() != y.len() {
        differ.push(format!("line counts {} and {}", x.len(), y.len()));
    }
    println!("netcmp: {} lines, {same} identical, {} equal with the never-written bytes masked, {} differ", x.len().max(y.len()), masked_same.len(), differ.len());
    for m in &masked_same {
        println!("  masked: {m}");
    }
    for d in differ.iter().take(4) {
        println!("  DIFFER: {d}");
    }
    std::process::exit(i32::from(!differ.is_empty()));
}
