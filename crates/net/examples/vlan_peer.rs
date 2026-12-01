//! (lane n9) The replay-only live harness (docs/lan-lane-scope.md N3 item 6): a Rust peer on socom-port's virtual
//! LAN (`net::vlan`) standing in for instance 1, handing the port's instance 0, at each field, the datagrams the
//! RECORDED instance 1 sent at that field (its `[net] F out` lines) -- the transport and the lockstep proved
//! before any datagram is generated. Usage: `vlan_peer DIR RECORD` (DIR the port's PLAT_NET_LAN directory, its
//! instance 0 listening on DIR/lan.sock; RECORD the peer's run.log). Prints what the port sent, by field, as
//! `[net] F in ...` lines on stdout (the record's instance-1 `in` lines, to compare), and a summary on stderr.
use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, rec) = (&a[1], &a[2]);
    let text = String::from_utf8_lossy(&std::fs::read(rec).expect("the peer's record")).into_owned();
    let mut outs: BTreeMap<u32, Vec<net::vlan::Dgram>> = BTreeMap::new();
    for l in text.lines() {
        if let Some(d) = net::record::datagram(l).filter(|d| d.dir == net::record::Dir::Out) {
            outs.entry(d.field).or_default().push(net::vlan::Dgram::from_line(&d).expect("an address"));
        }
    }
    let path = format!("{dir}/lan.sock");
    let sock = (0..1200)
        .find_map(|_| std::os::unix::net::UnixStream::connect(&path).ok().or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            None
        }))
        .expect("instance 0 never listened");
    let mut p = net::vlan::Peer { sock };
    let (mut fields, mut sent, mut got) = (0u32, 0usize, 0usize);
    let mut first = None;
    while let Some((field, ds)) = p.recv().expect("the port's list") {
        first.get_or_insert(field);
        for d in &ds {
            let ip = |a: [u8; 4]| format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3]);
            let hex: String = d.data.iter().map(|b| format!("{b:02x}")).collect();
            println!("[net] {field} in {}:{}>{}:{} {} {hex}", ip(d.src), d.sport, ip(d.dst), d.dport, d.data.len());
        }
        got += ds.len();
        let mine = outs.remove(&field).unwrap_or_default();
        sent += mine.len();
        if p.send(field, &mine).is_err() {
            break;
        }
        fields += 1;
    }
    let left: usize = outs.range(..).map(|(_, v)| v.len()).sum();
    eprintln!("vlan_peer: {fields} fields from {:?}, {sent} datagrams sent, {got} received, {left} recorded not sent", first);
}
