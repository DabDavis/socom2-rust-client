//! (lane n17) The boot's RSA key pair made from LargeInt.c's search (`net::lint::boot_pair`) against every
//! ClientConnects key the reference records show an instance sending: the instance by its address (10.0.0.1 is
//! instance 0), the RTC midnight (lan_record.sh's PLAT_CLOCK). Reads the same records as `send.rs` (`NET_RECORDS`
//! replaces the list); skips without the disc or the records.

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

#[test]
fn boot_key_pair_is_the_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    let Some((key, tables)) = oracle::disc().and_then(|mut disc| {
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).ok()?;
        let read = |va: u32, n: usize| ovl.zsealetc.at(va, n).map(|s| s.to_vec());
        Some((net::crypt::KeyPair::software(read)?, net::lint::Tables::read(read)?))
    }) else {
        println!("SKIP: no disc (the tables and the software key are OVL2's)");
        return;
    };
    let pairs: Vec<[u8; 64]> = (0..2u32).map(|id| net::lint::boot_pair(&tables, 0, 0x9E37_79B9u32.wrapping_mul(id + 1)).0).collect();
    let (mut seen, mut equal) = (0, 0);
    for path in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let mut sess = net::rt::Session::new(key.clone());
        for d in text.lines().filter_map(net::record::datagram) {
            let Ok(g) = sess.decode(d.peer(), &d.bytes) else { continue };
            let (net::record::Dir::Out, net::rt::Body::Dme(rs)) = (d.dir, &g.body) else { continue };
            for r in rs {
                if let net::dme::Record::Dme(net::dme::Dme::ClientConnects(c)) = r {
                    let id = if d.src.starts_with("10.0.0.1:") { 0 } else { 1 };
                    seen += 1;
                    if c.key == pairs[id] {
                        equal += 1;
                    } else {
                        println!("{}: instance {id}'s ClientConnects key is not the boot pair's", path.display());
                    }
                }
            }
        }
    }
    println!("{seen} ClientConnects keys sent, {equal} the boot pair's");
    assert_eq!(seen, equal);
}
