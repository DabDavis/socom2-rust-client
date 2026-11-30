//! Each datagram of a record's `[net]` lines decoded: `cargo run --release -p net --example netdump -- FILE
//! [FIELD_FROM [FIELD_TO]]` (SOCOM_ISO for the disc: the software key pair is OVL2's).

use net::rt::{Body, Session};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("a record file (net.live or run.log)");
    let from: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let to: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(u32::MAX);
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let key = net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec())).expect("the key pair");
    let mut s = Session::new(key);
    let text = String::from_utf8_lossy(&std::fs::read(path).expect("the record")).into_owned();
    for line in text.lines() {
        let Some(l) = net::record::datagram(line) else { continue };
        let d = s.decode(l.peer(), &l.bytes);
        if l.field < from || l.field > to {
            continue;
        }
        println!("{} {:?} {}>{} {} bytes", l.field, l.dir, l.src, l.dst, l.bytes.len());
        match d {
            Ok(d) => {
                println!("  flags {:02x} shared {:02x} id {:08x} seq {:08x} {:?} opaque {}", d.flags, d.shared, d.id, d.seq, d.seal, d.opaque());
                match &d.body {
                    Body::Dme(recs) => {
                        for r in recs {
                            if let net::dme::Record::Dme(net::dme::Dme::FieldUpdate(u)) = r {
                                let c = net::schema::class(u.class).map_or("?", |c| c.name);
                                println!("  {c} object {}:", u.index);
                                for f in &u.fields {
                                    if let Some((def, v)) = f.describe(u.class) {
                                        println!("    {} {}: {:?}", f.field, def.name, v);
                                    }
                                }
                            } else {
                                println!("  {r:?}");
                            }
                        }
                    }
                    b => println!("  {b:?}"),
                }
            }
            Err(e) => println!("  ERROR {e}"),
        }
    }
}
