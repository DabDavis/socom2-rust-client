//! Lane M16: the AI's AttackTick draws in the mission's rand stream, computed by the AI lane's model
//! (`sim::airand::frame_draws`, lane S34) instead of fed by count from the record's census.
//!
//! A mission record's `[rand]` lines (PLAT_RAND_TRACE=2) leave the bulk callers out -- the particle
//! tick's draws after each `[ms] Zp` and the overlay's after each `[ms] Zr` (the port's
//! `plat_rand_quiet`) -- so the AI lane's replay, which steps the LCG one `[rand]` line at a time from
//! the last seed, would lose the stream at the first particle tick. [`stream_log`] puts the quiet
//! draws back: every anchor (`Zp`, `Zr`) carries the port's draw count and 64-bit state, so the draws
//! after an anchor not traced before the next are the next anchor's count less this one's less the
//! `[rand]` lines between (the overlay's must come out its pixel count). Each restored draw is a
//! `[rand]` line carrying its own value, and the whole stream is held structurally: every anchor's
//! count and state reached exactly, every traced line's value the LCG's next.
//!
//! [`AiDraws`] then places each AttackTick in the stream (its first draw's index: `TickDraws::start`)
//! with the record's own draw count (the At line's `nd`) beside the model's (`ours` + `fed`): the
//! mission replay ([`crate::mzanim::Mission::zp_window`]) takes the window's AI draws as the model's
//! rather than the census's.

use std::io::BufRead;

/// The stream rebuilt: what was restored and whether it held.
#[derive(Clone, Debug, Default)]
pub struct Recon {
    /// `[rand]` lines in the record (traced) and the draws restored (quiet: particles, overlay)
    pub traced: u64,
    pub restored: u64,
    /// the overlay's restored draws against its pixel count (equal, differing)
    pub overlay: (usize, usize),
    /// anchors reached exactly (count and state), and not
    pub anchors: (usize, usize),
    /// traced values not the LCG's next
    pub values_bad: u64,
    /// gaps that came out negative (the anchors' order broken)
    pub gaps_bad: usize,
    pub first_bad: Option<String>,
    /// the At lines: their stream place and the record's draws inside (`nd`)
    pub at: Vec<(u64, u32)>,
}

fn lcg(s: u64) -> (u64, i32) {
    let n = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (n, ((n >> 32) & 0x7fff_ffff) as i32)
}

/// `hi:lo` and the 16-hex-digit state of a `Zp`/`Zr` field pair.
fn anchor(d: &str, s: &str) -> Option<(u64, u64)> {
    let (h, l) = d.split_once(':')?;
    let d = (u64::from_str_radix(h, 16).ok()? << 32) | u64::from_str_radix(l, 16).ok()?;
    Some((d, u64::from_str_radix(s, 16).ok()?))
}

enum Ev {
    Anchor { d: u64, s: u64, px: Option<u64> },
}

fn lines(path: &std::path::Path, mut f: impl FnMut(&str)) -> std::io::Result<()> {
    let mut r = gamez::runlog::open(path)?;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf)? == 0 {
            return Ok(());
        }
        while buf.last().is_some_and(|c| *c == b'\n' || *c == b'\r') {
            buf.pop();
        }
        f(&String::from_utf8_lossy(&buf));
    }
}

fn parse_anchor(l: &str) -> Option<Ev> {
    if let Some(r) = l.strip_prefix("[ms] Zp ") {
        let w: Vec<&str> = r.split(' ').collect();
        let (d, s) = anchor(w.first()?, w.get(1)?)?;
        return Some(Ev::Anchor { d, s, px: None });
    }
    if let Some(r) = l.strip_prefix("[ms] Zr ") {
        let w: Vec<&str> = r.split(' ').collect();
        let (d, s) = anchor(w.get(1)?, w.get(2)?)?;
        return Some(Ev::Anchor {
            d,
            s,
            px: Some(w.get(3)?.parse().ok()?),
        });
    }
    None
}

/// The record's `[rand]`, `[sim] F` and `[ai]` lines with the quiet draws restored after each anchor
/// (what `sim::airand` reads), and the reconstruction's census. MZ_NC=aigap: each particle tick's
/// restored draws one short (a negative control: the stream must break).
pub fn stream_log(path: &std::path::Path) -> std::io::Result<(String, Recon)> {
    stream_log_if(path, false)
}

/// [`stream_log`]; with `need_ai` a record with no `[ai] ` line stops after the first pass (empty).
pub fn stream_log_if(path: &std::path::Path, need_ai: bool) -> std::io::Result<(String, Recon)> {
    let nc_gap = std::env::var("MZ_NC").is_ok_and(|v| v == "aigap");
    // pass 1: each anchor's count and the traced lines before it
    let mut anchors: Vec<(u64, u64)> = Vec::new();
    let mut tc = 0u64;
    let mut ai = false;
    lines(path, |l| {
        ai |= l.starts_with("[ai] ");
        if let Some(r) = l.strip_prefix("[rand] ") {
            if !r.starts_with("seed") {
                tc += 1;
            }
        } else if let Some(Ev::Anchor { d, .. }) = parse_anchor(l) {
            anchors.push((tc, d));
        }
    })?;
    if need_ai && !ai {
        return Ok((String::new(), Recon::default()));
    }
    // the quiet draws after anchor k: the next anchor's count less its own less the traced between
    let mut rc = Recon::default();
    let gaps: Vec<u64> = (0..anchors.len())
        .map(|k| match anchors.get(k + 1) {
            Some(&(tn, dn)) => {
                let (t0, d0) = anchors[k];
                let g = dn as i64 - d0 as i64 - (tn - t0) as i64;
                if g < 0 {
                    rc.gaps_bad += 1;
                }
                g.max(0) as u64
            }
            // the last anchor: nothing after it is placed (the record's end)
            None => 0,
        })
        .collect();
    // pass 2: the lines out, the stream held
    let mut out = String::with_capacity(1 << 28);
    let (mut st, mut cnt) = (0u64, 0u64);
    let mut k = 0usize;
    let bad = |rc: &mut Recon, s: String| {
        if rc.first_bad.is_none() {
            rc.first_bad = Some(s);
        }
    };
    lines(path, |l| {
        if let Some(r) = l.strip_prefix("[rand] ") {
            if let Some(s) = r.strip_prefix("seed ") {
                st = s.trim().parse::<u32>().unwrap_or(0) as u64;
                out.push_str(l);
                out.push('\n');
                return;
            }
            let v: Option<i32> = r.rsplit(' ').next().and_then(|x| x.parse().ok());
            let (n, x) = lcg(st);
            st = n;
            cnt += 1;
            rc.traced += 1;
            if v != Some(x) {
                rc.values_bad += 1;
                bad(&mut rc, format!("draw {cnt}: the line's {v:?}, the LCG's {x}"));
            }
            out.push_str("[rand] ");
            out.push_str(&x.to_string());
            out.push('\n');
        } else if l.starts_with("[sim] F ") || l.starts_with("[ai] ") {
            if let Some(r) = l.strip_prefix("[ai] ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                if t.get(1) == Some(&"At") {
                    if let Some(nd) = t.iter().rposition(|x| *x == "nd").and_then(|i| t.get(i + 1)?.parse::<u32>().ok()) {
                        rc.at.push((cnt - u64::from(nd), nd));
                    }
                }
            }
            out.push_str(l);
            out.push('\n');
        } else if let Some(Ev::Anchor { d, s, px }) = parse_anchor(l) {
            if (cnt, st) == (d, s) {
                rc.anchors.0 += 1;
            } else {
                rc.anchors.1 += 1;
                bad(
                    &mut rc,
                    format!("anchor {k}: draw {cnt} state {st:016x} here, {d} {s:016x} the record's"),
                );
                (cnt, st) = (d, s);
            }
            let mut g = gaps.get(k).copied().unwrap_or(0);
            if let Some(px) = px {
                if g == px {
                    rc.overlay.0 += 1;
                } else {
                    rc.overlay.1 += 1;
                    bad(&mut rc, format!("anchor {k}: the overlay's gap {g}, its pixels {px}"));
                }
            } else if nc_gap && g > 0 {
                g -= 1;
            }
            for _ in 0..g {
                let (n, x) = lcg(st);
                st = n;
                out.push_str("[rand] ");
                out.push_str(&x.to_string());
                out.push('\n');
            }
            cnt += g;
            rc.restored += g;
            k += 1;
        }
    })?;
    Ok((out, rc))
}

/// One AttackTick in the stream: its first draw's index, the record's draws inside (`nd`) and the
/// model's (computed, fed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub start: u64,
    pub nd: u32,
    pub ours: u32,
    pub fed: u32,
}

/// The AI's AttackTick draws of a record, by stream place.
#[derive(Clone, Debug, Default)]
pub struct AiDraws {
    pub ticks: Vec<Tick>,
    pub recon: Recon,
    /// ticks the model's count differs from the record's nd (the first)
    pub nd_diff: usize,
    pub nd_first_diff: Option<String>,
    /// frames with AttackTick draws (frame_draws' entries)
    pub frames: usize,
}

impl AiDraws {
    /// The model's draws less the record's in `[lo, hi)` of the stream, and the record's `nd` there.
    pub fn window(&self, lo: u64, hi: u64) -> (i64, u64, u64, u64) {
        let i = self.ticks.partition_point(|t| t.start < lo);
        let (mut delta, mut nd, mut ours, mut fed) = (0i64, 0u64, 0u64, 0u64);
        for t in self.ticks[i..].iter().take_while(|t| t.start < hi) {
            delta += i64::from(t.ours + t.fed) - i64::from(t.nd);
            nd += u64::from(t.nd);
            ours += u64::from(t.ours);
            fed += u64::from(t.fed);
        }
        (delta, nd, ours, fed)
    }
}

/// The AI's AttackTick draws of a record carrying the AI's trace (`PLAT_AI_TRACE=1`: the `[ai] At`
/// lines), None on one without. The model is `sim::airand::frame_draws` with the gate (`gate`), or
/// with `neg` set `check_gate` under those switches (the negative controls).
pub fn load(
    path: &std::path::Path,
    gate: Option<&sim::airand::GateCtx>,
    neg: Option<sim::airand::Neg>,
) -> std::io::Result<Option<AiDraws>> {
    let (log, recon) = stream_log_if(path, true)?;
    if recon.at.is_empty() {
        return Ok(None);
    }
    let mut a = AiDraws::default();
    let ticks: Vec<sim::airand::TickDraws> = match neg {
        None => {
            let fd = sim::airand::frame_draws(&log, gate);
            a.frames = fd.len();
            fd.into_iter().flat_map(|f| f.ticks).collect()
        }
        Some(n) => sim::airand::check_gate(&log, n, gate)
            .tick_draws
            .into_iter()
            .filter(|t| t.ours + t.fed > 0)
            .collect(),
    };
    drop(log);
    // every At line of the record (nd), the model's draws at its place (a tick the model gives no draw
    // is 0 + 0); two lines at one place (an empty tick before another) give the model to the larger
    let mut model: std::collections::HashMap<u64, (u32, u32, usize, u32)> = Default::default();
    for t in &ticks {
        model.insert(t.start, (t.ours, t.fed, t.frame, t.id));
    }
    let mut at = recon.at.clone();
    at.sort_by_key(|x| (x.0, std::cmp::Reverse(x.1)));
    let mut last = None;
    for (start, n) in at {
        let (ours, fed, frame, id) = if last == Some(start) {
            (0, 0, 0, 0)
        } else {
            model.remove(&start).unwrap_or((0, 0, 0, 0))
        };
        last = Some(start);
        if ours + fed != n {
            a.nd_diff += 1;
            if a.nd_first_diff.is_none() {
                a.nd_first_diff = Some(format!(
                    "frame {frame} seal {id} at draw {start}: the model's {ours} + {fed} fed, the record's nd {n}"
                ));
            }
        }
        a.ticks.push(Tick { start, nd: n, ours, fed });
    }
    for (start, (ours, fed, frame, id)) in model {
        a.nd_diff += 1;
        if a.nd_first_diff.is_none() {
            a.nd_first_diff = Some(format!("frame {frame} seal {id}: a tick at draw {start} with no At line there"));
        }
        a.ticks.push(Tick { start, nd: 0, ours, fed });
    }
    a.ticks.sort_by_key(|t| t.start);
    a.recon = recon;
    Ok(Some(a))
}

/// [`load`] for M51 with the firing path's gate (`GateConsts` from the zsealetc overlay, M51's AI
/// maps); `neg` as [`load`]'s. None where the gate cannot be built or the record has no AI trace.
pub fn load_m51(
    path: &std::path::Path,
    files: &mut gamez::files::Files,
    zsealetc: &overlay::Overlay,
    neg: Option<sim::airand::Neg>,
) -> Option<AiDraws> {
    let k = sim::airand::GateConsts::new(zsealetc)?;
    let maps = sim::aimap::AiMaps::load(files, "m51", zsealetc).ok()?;
    let gc = sim::airand::GateCtx { k, maps: &maps };
    load(path, Some(&gc), neg).ok()?
}
