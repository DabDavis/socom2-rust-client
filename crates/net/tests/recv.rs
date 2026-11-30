//! Lane n3 (N3 step 1): each instance's inbound datagrams taken in as RT and DME do, the remote objects' bytes and the
//! messages handed to the game compared with the record's `field in` / `msg in` lines. Same records as `refs.rs`
//! (`NET_RECORDS` replaces the list); skips without the disc or the records.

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

#[test]
fn receive_side_applied() {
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
    let show: usize = std::env::var("NET_SHOW").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let (mut fields, mut feq, mut msgs, mut meq, mut div) = (0, 0, 0, 0, 0);
    for path in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let r = net::recv::run(&text, key.clone(), |_, _, _| {});
        println!(
            "{}: {} in; field in {}/{} equal, msg in {}/{} equal ({} unregistered struct bytes, {} past a message, not compared); {} divergences",
            path.display(), r.datagrams, r.fields_equal, r.fields, r.msgs_equal, r.msgs, r.unregistered, r.past_message, r.divergences.len()
        );
        for d in r.divergences.iter().take(show) {
            println!("  {d}");
        }
        fields += r.fields;
        feq += r.fields_equal;
        msgs += r.msgs;
        meq += r.msgs_equal;
        div += r.divergences.len();
    }
    println!("ALL: {} files; field in {feq}/{fields}, msg in {meq}/{msgs}; {div} divergences", paths.len());
    assert!(fields > 0);
    assert_eq!(div, 0);
}
