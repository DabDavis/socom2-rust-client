//! (lane n9) socom-port's virtual LAN (platform/net.c, `PLAT_NET_LAN=dir`) as a peer speaks it: a Unix stream
//! socket (`dir/lan.sock`, instance 0 listening, instance 1 connecting), and at every vertical blank F each side
//! writes `u32 field, u32 count` then `count` datagrams -- `lan_dgram`'s 16-byte head (source and destination IPv4
//! as host-order words, the two ports as u16, the length as i32; x86 little-endian) and the bytes -- then reads the
//! other's for the same F. A field that differs is fatal on the port ("the instances left lockstep").
//!
//! Instance n is 10.0.0.(n+1); the broadcast 10.0.0.255 reaches the other instance.

use std::io::{Read, Write};

/// One datagram on the virtual LAN (`lan_dgram`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dgram {
    pub src: [u8; 4],
    pub dst: [u8; 4],
    pub sport: u16,
    pub dport: u16,
    pub data: Vec<u8>,
}

impl Dgram {
    /// From a record's datagram line (`[net] F out|in SIP:SP>DIP:DP LEN HEX`).
    pub fn from_line(l: &crate::record::Line) -> Option<Dgram> {
        let ep = |s: &str| -> Option<([u8; 4], u16)> {
            let (ip, port) = s.split_once(':')?;
            let mut a = [0u8; 4];
            let mut it = ip.split('.');
            for b in a.iter_mut() {
                *b = it.next()?.parse().ok()?;
            }
            Some((a, port.parse().ok()?))
        };
        let (src, sport) = ep(&l.src)?;
        let (dst, dport) = ep(&l.dst)?;
        Some(Dgram { src, dst, sport, dport, data: l.bytes.clone() })
    }

    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&u32::from_be_bytes(self.src).to_le_bytes());
        out.extend_from_slice(&u32::from_be_bytes(self.dst).to_le_bytes());
        out.extend_from_slice(&self.sport.to_le_bytes());
        out.extend_from_slice(&self.dport.to_le_bytes());
        out.extend_from_slice(&(self.data.len() as i32).to_le_bytes());
        out.extend_from_slice(&self.data);
    }
}

/// One side of the lockstep exchange over the port's socket.
pub struct Peer<S: Read + Write> {
    pub sock: S,
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

impl<S: Read + Write> Peer<S> {
    /// The other side's list for its next field: (field, datagrams). `None`: the socket closed.
    pub fn recv(&mut self) -> std::io::Result<Option<(u32, Vec<Dgram>)>> {
        let mut h = [0u8; 8];
        match self.sock.read_exact(&mut h) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let (field, n) = (u32_at(&h, 0), u32_at(&h, 4));
        if n > 256 {
            return Err(std::io::Error::other(format!("{n} datagrams in field {field} (the port's most is 256)")));
        }
        let mut out = vec![];
        for _ in 0..n {
            let mut d = [0u8; 16];
            self.sock.read_exact(&mut d)?;
            let len = i32::from_le_bytes(d[12..16].try_into().unwrap());
            if !(0..=8192).contains(&len) {
                return Err(std::io::Error::other(format!("a datagram of {len} bytes")));
            }
            let mut data = vec![0u8; len as usize];
            self.sock.read_exact(&mut data)?;
            out.push(Dgram {
                src: u32_at(&d, 0).to_be_bytes(),
                dst: u32_at(&d, 4).to_be_bytes(),
                sport: u16::from_le_bytes([d[8], d[9]]),
                dport: u16::from_le_bytes([d[10], d[11]]),
                data,
            });
        }
        Ok(Some((field, out)))
    }

    /// This side's list for `field`.
    pub fn send(&mut self, field: u32, ds: &[Dgram]) -> std::io::Result<()> {
        let mut b = Vec::new();
        b.extend_from_slice(&field.to_le_bytes());
        b.extend_from_slice(&(ds.len() as u32).to_le_bytes());
        for d in ds {
            d.put(&mut b);
        }
        self.sock.write_all(&b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list goes over the socket as net.c lays it out and comes back the same.
    #[test]
    fn a_field_list_round_trips() {
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        let (mut a, mut b) = (Peer { sock: a }, Peer { sock: b });
        let d = Dgram { src: [10, 0, 0, 2], dst: [10, 0, 0, 255], sport: 3658, dport: 3658, data: vec![1, 2, 3] };
        a.send(7, &[d.clone(), Dgram { data: vec![], ..d.clone() }]).unwrap();
        let (f, ds) = b.recv().unwrap().unwrap();
        assert_eq!((f, ds.len()), (7, 2));
        assert_eq!(ds[0], d);
        // the head as net.c's lan_dgram: host-order addresses, ports, length, little-endian
        let mut w = vec![];
        d.put(&mut w);
        assert_eq!(&w[..16], &[2, 0, 0, 10, 0xff, 0, 0, 10, 0x4a, 0x0e, 0x4a, 0x0e, 3, 0, 0, 0]);
        drop(a);
        assert!(b.recv().unwrap().is_none());
    }
}
