//! (lane n17) The boot's RSA key pair from LargeInt.c's search (`net::lint`): `netrsa RUNLOG` reads an instance's
//! record and makes its pair from the seed alone -- the instance (`[net] lan: instance N`) giving the platform's seed
//! word, the RTC midnight (lan_record.sh's PLAT_CLOCK) -- then holds it to the record: the draws at field 5 after
//! the `seedMTUsingArray` of 0x2EB3AE77 (a `PLAT_NET_TRACE>=3` record), and the ClientConnects key this instance sent
//! (decoded with OVL2's software key).
fn main() {
    let path = std::env::args().nth(1).expect("netrsa RUNLOG");
    let text = String::from_utf8_lossy(&std::fs::read(&path).expect("the record")).into_owned();
    let id = if text.lines().any(|l| l.starts_with("[net] lan: instance 0 ")) { 0u32 } else { 1 };
    let (tables, sw) = {
        let mut disc = oracle::disc().expect("the disc");
        let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
        let read = |va: u32, n: usize| ovl.zsealetc.at(va, n).map(|s| s.to_vec());
        (net::lint::Tables::read(read).expect("lintPrime's tables"), net::crypt::KeyPair::software(read).expect("the software key"))
    };
    let seed = net::lint::boot_seed(1_068_508_800 % 86_400, 0x9E37_79B9u32.wrapping_mul(id + 1));
    // the traced seed array and draws, where the record has them
    let mut traced_seed = None;
    let mut draws = Vec::new();
    for l in text.lines() {
        if let Some(r) = l.split(" call seedMTUsingArray(").nth(1) {
            let w: Vec<u32> = r.split(' ').skip(1).filter_map(|w| u32::from_str_radix(w, 16).ok()).collect();
            if w.first() == Some(&net::lint::RANDOMIZE_SEED) {
                traced_seed = Some(w);
                continue;
            }
            if traced_seed.is_some() {
                break;
            }
        } else if let Some(r) = l.split(" call randomMT -> ").nth(1)
            && traced_seed.is_some()
        {
            draws.push(u32::from_str_radix(&r[..8], 16).unwrap());
        }
    }
    match &traced_seed {
        Some(t) => println!("netrsa: instance {id}: the seed array {} the traced one", if *t == seed { "equal to" } else { "NOT" }),
        None => println!("netrsa: instance {id}: no traced seed (PLAT_NET_TRACE<3)"),
    }
    let mut mt = net::mt::Mt::from_array(&seed);
    let mut counted = mt.clone();
    let t0 = std::time::Instant::now();
    let (public, private) = net::lint::key_pair([0; 32], &tables, &mut mt);
    let ms = t0.elapsed().as_millis();
    // the draws the pair took: the generator's from the seed, against the trace
    let mut n = 0;
    while counted.clone().draw() != mt.clone().draw() {
        counted.draw();
        n += 1;
    }
    let mut again = net::mt::Mt::from_array(&seed);
    let made: Vec<u32> = (0..n).map(|_| again.draw()).collect();
    if !draws.is_empty() {
        let k = draws.iter().take(n).zip(&made).take_while(|(a, b)| a == b).count();
        println!("  draws: the pair took {n}, the trace shows {} before the next seed: {k} equal in order", draws.len());
    } else {
        println!("  draws: the pair took {n}");
    }
    // the record's ClientConnects from this instance
    let mut sess = net::rt::Session::new(sw.clone());
    let mut rec_key = None;
    for d in text.lines().filter_map(net::record::datagram) {
        let Ok(g) = sess.decode(d.peer(), &d.bytes) else { continue };
        if d.dir != net::record::Dir::Out {
            continue;
        }
        if let net::rt::Body::Dme(rs) = &g.body {
            for r in rs {
                if let net::dme::Record::Dme(net::dme::Dme::ClientConnects(c)) = r {
                    rec_key.get_or_insert(c.key);
                }
            }
        }
    }
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    println!("  public  {} ({ms} ms)", hex(&public));
    println!("  private {}", hex(&private[..16]));
    match rec_key {
        Some(k) => println!("  the record's ClientConnects key {}: {}", hex(&k[..16]), if k == public { "EQUAL" } else { "differs" }),
        None => println!("  the record sends no ClientConnects"),
    }
    // the pair works: a block sealed with the public key opens with the private one
    let pair = net::crypt::KeyPair { modulus: public, private };
    let msg = [7u8; 64];
    let sealed = net::crypt::rsa_seal(&pair.modulus, &msg);
    println!("  sealed then opened with the pair: {}", net::crypt::rsa_open(&pair, net::crypt::trailer(net::crypt::KeyClass::Software, &msg), &sealed).is_some_and(|o| o == msg));
}
