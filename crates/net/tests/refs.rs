//! Lane netrs (N2): every datagram of the LAN reference records decoded and written back byte for byte.
//!
//! The records (game-derived, never in the repository): lane netjoin's `~/.cache/socom-netjoin` (ref-quiet,
//! ref-combat: host and joiner, two attempts, their replays) and lane netkill2's `~/.cache/socom-netkill2` (the
//! kill record, its replays, its NET=3 run). Each instance's file is one console's view: `net.live` /
//! `net.replay`, or a run's `run.log` where the directory has no `net.live` (the NET=3 run). `NET_RECORDS`
//! (colon-separated directories) replaces the list.
//!
//! Held, for each datagram: decode -> encode gives the same bytes (every byte a named field or an explicit pad,
//! the trailer's hash recomputed, the cipher re-applied); the NET=3 run's KM_Encrypt input equals the plaintext of
//! the sealed datagram sent after it. Skips without the disc (the title's software key is read off it) or without
//! the records.

use net::record::{self, Dir};
use net::rt::{Seal, Session};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    ents.sort();
    let has_live = ents.iter().any(|p| p.file_name().is_some_and(|n| n == "net.live"));
    for p in ents {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() && name != "mc" {
            files(&p, out);
        } else if name == "net.live" || name == "net.replay" || (name == "run.log" && !has_live) {
            out.push(p);
        }
    }
}

fn software_key() -> Option<net::crypt::KeyPair> {
    let mut disc = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).ok()?;
    net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
}

#[derive(Default)]
struct Tally {
    datagrams: usize,
    typed: usize,
    opaque_bytes: usize,
    by_kind: BTreeMap<String, (usize, usize)>,
}

#[test]
fn refs_round_trip() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    if paths.is_empty() {
        println!("SKIP: no records");
        return;
    }
    let Some(key) = software_key() else {
        println!("SKIP: no disc (the software key pair is OVL2's)");
        return;
    };
    let mut all = Tally::default();
    let mut failures = Vec::new();
    let mut n3_checked = 0;
    let mut n3_left = 0;
    for path in &paths {
        let text = std::fs::read(path).unwrap();
        let text = String::from_utf8_lossy(&text);
        let mut s = Session::new(key.clone());
        let mut t = Tally::default();
        let mut pending: Vec<record::Encrypt> = Vec::new();
        for line in text.lines() {
            if !line.starts_with("[net] ") {
                continue;
            }
            if let Some(e) = record::encrypt(line) {
                pending.push(e);
                continue;
            }
            let Some(l) = record::datagram(line) else { continue };
            t.datagrams += 1;
            let d = match s.decode(l.peer(), &l.bytes) {
                Ok(d) => d,
                Err(e) => {
                    failures.push(format!("{} field {} {:?}: decode: {e}", path.display(), l.field, l.dir));
                    continue;
                }
            };
            match s.encode(&d) {
                Ok(b) if b == l.bytes => {}
                Ok(b) => failures.push(format!("{} field {}: re-encoded differs\n  rec {:02x?}\n  enc {:02x?}", path.display(), l.field, l.bytes, b)),
                Err(e) => failures.push(format!("{} field {}: encode: {e}", path.display(), l.field)),
            }
            // NET=3: a sealed datagram sent goes out after its KM_Encrypt line (the call precedes the send)
            if l.dir == Dir::Out && matches!(d.seal, Seal::Sealed { .. }) && !pending.is_empty() {
                let plain = Session::payload(&d).unwrap();
                match pending.iter().position(|e| e.plain == plain) {
                    Some(i) => {
                        pending.remove(i);
                        n3_checked += 1;
                    }
                    None => failures.push(format!("{} field {}: no KM_Encrypt input equals the plaintext", path.display(), l.field)),
                }
            }
            let op = d.opaque();
            if op == 0 {
                t.typed += 1;
            }
            t.opaque_bytes += op;
            for (k, o) in d.kinds() {
                let e = t.by_kind.entry(k).or_default();
                e.0 += 1;
                e.1 += (o > 0) as usize;
            }
        }
        n3_left += pending.len();
        println!(
            "{}: {} datagrams, {} fully typed, {} with opaque bytes ({} bytes)",
            path.display(),
            t.datagrams,
            t.typed,
            t.datagrams - t.typed,
            t.opaque_bytes
        );
        all.datagrams += t.datagrams;
        all.typed += t.typed;
        all.opaque_bytes += t.opaque_bytes;
        for (k, v) in t.by_kind {
            let e = all.by_kind.entry(k).or_default();
            e.0 += v.0;
            e.1 += v.1;
        }
    }
    println!("ALL: {} files, {} datagrams, {} fully typed, {} opaque bytes; {} KM_Encrypt inputs matched to the sealed datagram sent after them, {} left unsent", paths.len(), all.datagrams, all.typed, all.opaque_bytes, n3_checked, n3_left);
    println!("by kind (records, of them carrying opaque bytes):");
    for (k, (n, o)) in &all.by_kind {
        println!("  {k:28} {n:7} {o:7}");
    }
    for f in failures.iter().take(20) {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
    assert!(all.datagrams > 0);
}
