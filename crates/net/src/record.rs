//! The port's `[net]` lines (socom-port's LAN records: `tools/lan_record.sh`, `PLAT_NET_TRACE`): each datagram as
//! it left or reached the instance, `[net] <field> out|in <src>><dst> <len> <hex>`, and at trace level 3 the key
//! master's input, `[net] <field> call KM_Encrypt(<client>, <n> bytes) <hex>`. Records are game-derived and live in
//! `~/.cache`, never in a repository.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Out,
    In,
}

#[derive(Clone, Debug)]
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
