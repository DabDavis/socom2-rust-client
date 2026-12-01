//! The port's `[net]` lines (socom-port's LAN records: `tools/lan_record.sh`, `PLAT_NET_TRACE`): each datagram as
//! it left or reached the instance, `[net] <field> out|in <src>><dst> <len> <hex>`, and at trace level 3 the key
//! master's input, `[net] <field> call KM_Encrypt(<client>, <n> bytes) <hex>`. Records are game-derived and live in
//! `~/.cache`, never in a repository.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Out,
    In,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub field: u32,
    pub dir: Dir,
    pub src: String,
    pub dst: String,
    pub bytes: Vec<u8>,
}

impl Line {
    /// The other end's address (the peer a key belongs to).
    pub fn peer(&self) -> &str {
        let a = if self.dir == Dir::Out { &self.dst } else { &self.src };
        a.split(':').next().unwrap_or(a)
    }
}

/// `KM_Encrypt`'s input as the NET=3 trace prints it.
#[derive(Clone, Debug)]
pub struct Encrypt {
    pub field: u32,
    pub client: i32,
    pub plain: Vec<u8>,
}

pub fn hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// A datagram line, or `None` for any other.
pub fn datagram(line: &str) -> Option<Line> {
    let rest = line.strip_prefix("[net] ")?;
    let mut w = rest.split(' ');
    let field = w.next()?.parse().ok()?;
    let dir = match w.next()? {
        "out" => Dir::Out,
        "in" => Dir::In,
        _ => return None,
    };
    let (src, dst) = w.next()?.split_once('>')?;
    let len: usize = w.next()?.parse().ok()?;
    let bytes = hex(w.next()?)?;
    (bytes.len() == len && w.next().is_none()).then(|| Line { field, dir, src: src.into(), dst: dst.into(), bytes })
}

pub fn encrypt(line: &str) -> Option<Encrypt> {
    let rest = line.strip_prefix("[net] ")?;
    let (field, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix("call KM_Encrypt(")?;
    let (client, rest) = rest.split_once(", ")?;
    let (n, rest) = rest.split_once(" bytes) ")?;
    let plain = hex(rest.trim_end())?;
    let (field, client) = (field.parse().ok()?, client.parse().ok()?);
    (plain.len() == n.parse::<usize>().ok()?).then_some(Encrypt { field, client, plain })
}

/// What the game handed DME and RT, and when RT's socket ran: the `[net]` lines the send side is generated from
/// (lane netsend; platform/net_trace.c names each).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `field out OBJ class C n N HEX`: `func_0061A488`'s object update at its send -- each field due and changed,
    /// its id then its bytes (the record's body after the class, count and index).
    FieldOut { field: u32, index: u16, class: u8, n: u8, pairs: Vec<u8> },
    /// `msg out NAME type T class C conn K to TO now|queued SIZE HEX`: `CZNetwork::zNetSendApplicationMessage`.
    MsgOut { field: u32, ty: u8, class: u8, to: i32, now: bool, data: Vec<u8> },
    /// `time net N`: DME's `NetGetTime` as `zNetUpdate` reads it last (`CurrentNetTime`, ms).
    TimeNet { field: u32, time: u32 },
    /// `call sceBInetRecvFrom(...) -> N`: RT took one datagram off the socket (N bytes; 0 none).
    Recv { field: u32, n: usize },
    /// `call rt_comm_send_to(ADDR:PORT, N bytes)`: RT put one datagram on the wire.
    Send { field: u32, dst: String, n: usize },
    /// A datagram as it left or reached the instance (`out` / `in`).
    Datagram(Line),
    /// (lane n17) One send of RT's flush on the connection as the clock model placed it (`net::rtconn`, not a record
    /// line): [`crate::send::Sender`] sends what its ring holds then, the record's next connected `out` line the
    /// comparison.
    Flush { field: u32 },
}

impl Event {
    pub fn field(&self) -> u32 {
        match self {
            Event::FieldOut { field, .. }
            | Event::MsgOut { field, .. }
            | Event::TimeNet { field, .. }
            | Event::Recv { field, .. }
            | Event::Send { field, .. }
            | Event::Flush { field } => *field,
            Event::Datagram(l) => l.field,
        }
    }
}

/// One `[net]` line as an [`Event`], or `None` for any other.
pub fn event(line: &str) -> Option<Event> {
    if let Some(l) = datagram(line) {
        return Some(Event::Datagram(l));
    }
    let rest = line.strip_prefix("[net] ")?;
    let (field, rest) = rest.split_once(' ')?;
    let field: u32 = field.parse().ok()?;
    if let Some(r) = rest.strip_prefix("field out ") {
        let w: Vec<&str> = r.split(' ').collect();
        if w.len() != 6 || w[1] != "class" || w[3] != "n" {
            return None;
        }
        return Some(Event::FieldOut {
            field,
            index: w[0].parse::<i32>().ok()? as u16,
            class: w[2].parse().ok()?,
            n: w[4].parse().ok()?,
            pairs: hex(w[5])?,
        });
    }
    if let Some(r) = rest.strip_prefix("msg out ") {
        // the name may hold spaces: read from " type " on
        let (_, r) = r.split_once(" type ")?;
        let w: Vec<&str> = r.split(' ').collect();
        if w.len() < 9 || w[1] != "class" || w[3] != "conn" || w[5] != "to" {
            return None;
        }
        let size: usize = w[8].parse().ok()?;
        let data = if size > 0 { hex(w.get(9)?)? } else { Vec::new() };
        let (ty, class, to) = (w[0].parse().ok()?, w[2].parse::<i32>().ok()? as u8, w[6].parse().ok()?);
        return (data.len() == size).then_some(Event::MsgOut { field, ty, class, to, now: w[7] == "now", data });
    }
    if let Some(r) = rest.strip_prefix("time net ") {
        return Some(Event::TimeNet { field, time: r.split(' ').next()?.parse::<i64>().ok()? as u32 });
    }
    if let Some(r) = rest.strip_prefix("call sceBInetRecvFrom(") {
        let (_, r) = r.split_once(") -> ")?;
        return Some(Event::Recv { field, n: r.split(' ').next()?.parse().ok()? });
    }
    if let Some(r) = rest.strip_prefix("call rt_comm_send_to(") {
        let (dst, r) = r.split_once(", ")?;
        let (n, _) = r.split_once(" bytes)")?;
        return Some(Event::Send { field, dst: dst.into(), n: n.parse().ok()? });
    }
    None
}
