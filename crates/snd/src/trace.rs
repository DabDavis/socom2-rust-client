//! The port's `[snd]` trace (socom-port `platform/snd_trace.c`, `PLAT_SND_TRACE=1`): every call the
//! game makes to 989SND's two RPC servers, decoded, in the order made, at its field.
//!
//! ```text
//! [snd] <field> C <cmd> <name>(<args>) -> <result>             a command sent alone
//! [snd] <field> B <i>/<n> <cmd> <name>(<args>) -> <result>     a command in a batch (RPC 77)
//! [snd] <field> L 3 BankLoadByLoc(<sector>, <offset>) -> bank <handle>
//! [snd] <field> L 2 BankLoad("<name>", <offset>) -> bank <handle>
//! [snd] <field> R <n>                                            the line above, n more times
//! [snd] <field> V                                                the server's mix reached the field
//! ```
//!
//! The arguments are every word the command carried, printed by kind (`d` decimal, `x`/`p` hex with
//! `0x` or a bare `0`, `bank 0x..`, `h0x..`, `vol|off` two halves): all of them reversible to the
//! words. A `V` line (lane snd4) is where the port's server mixed to (`field * 48000 * 1001 / 60000`
//! samples) -- the virtual clock's spin fields advance the field counter without a mix, so the mix
//! points are these lines, not the field numbers. The result is the port server's answer: a replay
//! that agrees on every one is making the same handles.

/// One record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rec {
    /// A command on 0x123456, its words and the port's result.
    Cmd { field: u32, no: i32, words: Vec<u32>, result: i32 },
    /// The loader by location: sector, offset, the port's handle.
    LoadLoc { field: u32, lsn: u32, offset: u32, bank: u32 },
    /// The loader by name.
    LoadName { field: u32, name: String, offset: u32, bank: u32 },
    /// The mix reached this field.
    Mix { field: u32 },
}

fn num(s: &str) -> Option<u32> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let v = if let Some(h) = s.strip_prefix("0x") {
        u32::from_str_radix(h, 16).ok()?
    } else {
        s.parse::<u64>().ok()? as u32
    };
    Some(if neg { v.wrapping_neg() } else { v })
}

/// One argument back to its word.
fn word(a: &str) -> Option<u32> {
    let a = a.trim();
    if let Some(r) = a.strip_prefix("bank ") {
        return num(r);
    }
    if let Some(r) = a.strip_prefix('h').or_else(|| a.strip_prefix('p')) {
        return num(r);
    }
    if let Some((v, o)) = a.split_once('|') {
        return Some((num(v)? << 16) | (num(o)? & 0xFFFF));
    }
    num(a)
}

/// Parses a trace: the `[snd] ` lines of a run's log (anything else is skipped). `R` lines are
/// expanded into their repeats. A trace without `V` lines (made before lane snd4) gets one at each
/// new field. Err names the first line that does not parse.
pub fn parse(text: &str) -> Result<Vec<Rec>, String> {
    let mut out: Vec<Rec> = Vec::new();
    let mut last_cmd: Option<Rec> = None;
    for (ln, line) in text.lines().enumerate() {
        let Some(rest) = line.strip_prefix("[snd] ") else { continue };
        let bad = || format!("line {}: {line}", ln + 1);
        let mut it = rest.splitn(3, ' ');
        let field: u32 = it.next().and_then(|f| f.parse().ok()).ok_or_else(bad)?;
        let kind = it.next().ok_or_else(bad)?;
        let tail = it.next().unwrap_or("");
        match kind {
            "V" => {
                out.push(Rec::Mix { field });
                last_cmd = None;
            }
            "R" => {
                let n: usize = tail.trim().parse().map_err(|_| bad())?;
                let r = last_cmd.clone().ok_or_else(bad)?;
                out.extend(std::iter::repeat_n(r, n));
            }
            "C" | "B" => {
                let tail = if kind == "B" {
                    let (pos, t) = tail.split_once(' ').ok_or_else(bad)?;
                    if pos == "??" {
                        continue; // a batch that did not parse on the port's side: noted there
                    }
                    t
                } else {
                    tail
                };
                let (no, t) = tail.split_once(' ').ok_or_else(bad)?;
                let no: i32 = no.parse().map_err(|_| bad())?;
                let open = t.find('(').ok_or_else(bad)?;
                let close = t.rfind(") -> ").ok_or_else(bad)?;
                let args = &t[open + 1..close];
                let result = num(&t[close + 5..]).ok_or_else(bad)? as i32;
                let words = if args.is_empty() {
                    Vec::new()
                } else {
                    args.split(", ").map(word).collect::<Option<Vec<_>>>().ok_or_else(bad)?
                };
                let r = Rec::Cmd { field, no, words, result };
                last_cmd = Some(r.clone());
                out.push(r);
            }
            "L" => {
                last_cmd = None;
                let open = tail.find('(').ok_or_else(bad)?;
                let close = tail.rfind(") -> bank ").ok_or_else(bad)?;
                let bank = num(&tail[close + 10..]).ok_or_else(bad)?;
                let args = &tail[open + 1..close];
                if tail.starts_with("3 ") {
                    let (a, b) = args.split_once(", ").ok_or_else(bad)?;
                    out.push(Rec::LoadLoc { field, lsn: num(a).ok_or_else(bad)?, offset: num(b).ok_or_else(bad)?, bank });
                } else if tail.starts_with("2 ") {
                    let (a, b) = args.rsplit_once(", ").ok_or_else(bad)?;
                    let name = a.trim_matches('"').to_string();
                    out.push(Rec::LoadName { field, name, offset: num(b).ok_or_else(bad)?, bank });
                }
            }
            _ => return Err(bad()),
        }
    }
    if !out.iter().any(|r| matches!(r, Rec::Mix { .. })) {
        // a trace from before lane snd4 has no mix points: the server mixed at each field's vertical
        // blank, before the field's commands (exact unless the run spun fields on the virtual clock)
        let mut with = Vec::with_capacity(out.len());
        let mut last = None;
        for r in out {
            let f = r.field();
            if last != Some(f) {
                with.push(Rec::Mix { field: f });
                last = Some(f);
            }
            with.push(r);
        }
        return Ok(with);
    }
    Ok(out)
}

impl Rec {
    pub fn field(&self) -> u32 {
        match self {
            Rec::Cmd { field, .. } | Rec::LoadLoc { field, .. } | Rec::LoadName { field, .. } | Rec::Mix { field } => *field,
        }
    }
}

/// The samples a field's mix reaches: the port's `field * 48000 * 1001 / 60000`.
pub fn field_sample(field: u32) -> u64 {
    field as u64 * 48000 * 1001 / 60000
}
