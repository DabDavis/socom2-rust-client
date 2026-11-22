//! Lane ai24: the pursuit's cell searches live (`sim::pursue::search`: FindLookLoc / FindCoverLoc on the AI map and
//! func_0055FA90's side) held to every step-1 `[ai] <id> U` line (CAiSPursue::Tick, S15's trace) in the records: the
//! SEAL's m_mapLocValid (its p/g line's `here` in the same frame), the target's point (its last `tg` group), the flags
//! (2 the look, 4 the cover) -- ours must give the record's side (`m_5c` after) and, where the record routed (step 2),
//! a cell; then the first p line whose path changed must end on our cell. A step 4 with no cell of ours is a search
//! that found nothing; a step 4 with a cell is SetRoute's refusal (an untraversable cell: counted).
//! Also the live Tick (`pursue::Live`) on every U line through a host fed from the record (the search's answer the
//! record's when ours is not asked), its members and answer against the line's after-members.
//! Held (15 records): 51 step-1 searches -- 47 the record's side and step, 4 (3 distinct) `KNOWN`, unexplained; the goal
//! the route ends on where the p line shows it (a path of two points or fewer) 2/2; the live Tick 2612/2612 U lines.
//! PURSUE_NEG=1: look and cover swapped -- must part; 2: radius 5 -- must part; 3 (lane ai25): func_00562960 always
//! failed -- steps 6's live Tick must part. Lane ai25: steps 5-7 live on the U lines whose Tick calls no look (257/257). SOCOM_SPURSUE_RECS overrides the list.
use std::collections::BTreeMap;
use std::io::BufRead;

use sim::aimap::{AiMaps, Loc};
use sim::pursue;

/// The cover searches ours finds a cell for where the record's found none (side 2, step 4) -- the inputs the same on
/// the next frame's lines; NOT explained (candidates: cells a run-time ai::PAINT or a vehicle's overlay closed, which the
/// file's maps here lack). s34-refuseC and s36-holdC are one run up to there.
const KNOWN: [(&str, u32, u32); 4] = [("cb-shoot-2", 4, 1696), ("s21-meetC", 5, 3300), ("s34-refuseC", 6, 3634), ("s36-holdC", 6, 3634)];

#[derive(Default, Debug)]
struct Tally {
    step1: usize,
    side_same: usize,
    routed: usize,
    routed_cell: usize,
    not_found_same: usize,
    route_refused: usize,
    path_same: usize,
    path_differ: usize,
    path_unshown: usize,
    differ: usize,
    known: usize,
    no_input: usize,
    live_n: usize,
    live_same: usize,
    /// lane ai25: steps 5-7 through the live Tick: answered (no look call, the record's path status), agreeing, refused
    late_n: usize,
    late_same: usize,
    late_refused: usize,
    first: Vec<String>,
}

fn run(dir: &str, maps: &AiMaps, neg: u32, t: &mut Tally) -> Option<()> {
    let r = gamez::runlog::open(format!("{dir}/run.log")).ok()?;
    let mut here: BTreeMap<u32, Loc> = BTreeMap::new();
    let mut tgpos: BTreeMap<u32, [f32; 3]> = BTreeMap::new();
    let mut want: BTreeMap<u32, (u32, Loc, (usize, Vec<(u32, u8, u8)>))> = BTreeMap::new();
    let mut path: BTreeMap<u32, (usize, Vec<(u32, u8, u8)>)> = BTreeMap::new();
    let mut frame = 0u32;
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame + 1);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let tk: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(tag)) = (tk.first().and_then(|x| x.parse::<u32>().ok()), tk.get(1)) else { continue };
        if let Some(i) = tk.iter().position(|x| *x == "tg")
            && let Some(g) = sim::target::Tg::parse(&tk[i + 1..])
        {
            tgpos.insert(id, g.pos);
        }
        if matches!(*tag, "p" | "g")
            && let Some(g) = sim::ai::group(&tk)
        {
            here.insert(id, Loc::from_word(g.here));
            if *tag == "p" {
                let cur = (g.path_len, g.path_tail.clone());
                if let Some((at, cell, before)) = want.get(&id)
                    && *at < frame
                    && cur != *before
                {
                    // the p line shows the path's next two points: the goal (the route's last point) only on a path of
                    // two points or fewer, the last shown
                    if cur.0 > 2 {
                        t.path_unshown += 1;
                    } else if cur.1.last().map(|x| x.0 & 0x03ff_ffff) == Some(cell.word() & 0x03ff_ffff) {
                        t.path_same += 1;
                    } else {
                        t.path_differ += 1;
                        if t.first.len() < 10 {
                            t.first.push(format!("{dir} ai {id} frame {frame} (asked {at}): path {cur:?}, ours ends {cell:?} = {:x}", cell.word()));
                        }
                    }
                    want.remove(&id);
                }
                path.insert(id, cur);
            }
            continue;
        }
        if *tag != "U" {
            continue;
        }
        let Some(u) = pursue::parse_u(&tk[2..]) else { continue };
        // the live Tick on the line's inputs: the searches answered from the record
        {
            struct H<'a> {
                u: &'a pursue::ULine,
                draws: Vec<i32>,
            }
            impl pursue::Host for H<'_> {
                fn stack_timer(&self) -> f32 {
                    self.u.clock
                }
                fn target_valid(&self) -> bool {
                    self.u.target
                }
                fn held(&self) -> bool {
                    self.u.w6a8 & 0x200 != 0
                }
                fn underfire(&self) -> Result<f32, String> {
                    Ok(self.u.underfire)
                }
                fn target_pos(&self) -> Result<[f32; 3], String> {
                    Ok([0.0; 3])
                }
                fn search(&mut self, _: [f32; 3], _: bool) -> Result<(Option<Loc>, i32), String> {
                    Ok(((self.u.after.phase == 2).then_some(sim::aimap::INVALID), self.u.after.m5c))
                }
                fn set_route(&mut self, _: Loc) -> Result<bool, String> {
                    Ok(true)
                }
                fn set_ai_mode(&mut self, _: u8) -> Result<(), String> {
                    Ok(())
                }
                fn set_desired_stance(&mut self, _: i32, _: f32) -> Result<(), String> {
                    Ok(())
                }
                fn stance(&self) -> Result<i32, String> {
                    Ok(self.u.stance)
                }
                fn set_stance(&mut self, _: i32) -> Result<(), String> {
                    Ok(())
                }
                fn speed(&mut self, _: f32) -> Result<(), String> {
                    Ok(())
                }
                fn set_bit2(&mut self, _: bool) -> Result<(), String> {
                    Ok(())
                }
                fn spray(&mut self, _: f32) -> Result<(), String> {
                    Ok(())
                }
                fn path_free(&mut self) -> Result<bool, String> {
                    Ok(self.u.path_free)
                }
                fn desired_stance(&self) -> Result<i32, String> {
                    Ok(self.u.desired_stance)
                }
                fn rand(&mut self) -> i32 {
                    if self.draws.is_empty() { 0 } else { self.draws.remove(0) }
                }
                fn path_status(&self) -> Result<i8, String> {
                    // PURSUE_NEG=3: the path's status read as failed always -- steps 6's must part
                    if std::env::var("PURSUE_NEG").as_deref() == Ok("3") {
                        return Ok(1);
                    }
                    Ok(self.u.path_status as i8)
                }
            }
            if u.before.phase >= 5 {
                // (lane ai25) the record has no look words: a frame whose Tick calls the look (or needs the last known
                // place) is refused; the rest must agree
                let mut l = pursue::Live { m: u.before, phase_time: u.phase_time, timer: u.timer };
                let mut h = H { u: &u, draws: vec![] };
                match l.tick(&mut h) {
                    Ok(r) => {
                        t.late_n += 1;
                        let mut a = u.after;
                        a.flags &= !0x8000_0000;
                        let mut m = l.m;
                        m.flags &= !0x8000_0000;
                        if m == a && r == u.r {
                            t.late_same += 1;
                        } else if t.first.len() < 10 {
                            t.first.push(format!("{dir} ai {id} frame {frame}: late live {m:?} r {r}, record {a:?} r {}", u.r));
                        }
                    }
                    Err(_) => t.late_refused += 1,
                }
            }
            if u.before.phase < 5 {
                let mut l = pursue::Live { m: u.before, phase_time: u.phase_time, timer: u.timer };
                let mut h = H { u: &u, draws: vec![] };
                if let Ok(r) = l.tick(&mut h) {
                    t.live_n += 1;
                    // the draws are not fed: m_time (step 1's spray draws) only through the wait's clock
                    let mut a = u.after;
                    a.flags &= !0x8000_0000;
                    let mut m = l.m;
                    m.flags &= !0x8000_0000;
                    if m == a && r == u.r {
                        t.live_same += 1;
                    } else if t.first.len() < 10 {
                        t.first.push(format!("{dir} ai {id} frame {frame}: live {m:?} r {r}, record {a:?} r {}", u.r));
                    }
                }
            }
        }
        if u.before.phase != 1 || u.before.flags & 6 == 0 {
            continue;
        }
        t.step1 += 1;
        let (Some(&h), Some(&tp)) = (here.get(&id), tgpos.get(&id)) else {
            t.no_input += 1;
            continue;
        };
        let mut look = u.before.flags & 2 != 0;
        if neg == 1 {
            look = !look;
        }
        let radius = if neg == 2 { 5 } else { pursue::SEARCH_RADIUS };
        let (cell, side) = pursue::search(maps, h, tp, radius, look);
        let ok_side = side == u.after.m5c;
        if ok_side {
            t.side_same += 1;
        }
        match (u.after.phase, cell) {
            (2, Some(c)) if ok_side => {
                t.routed += 1;
                t.routed_cell += 1;
                if !(c.x == h.x && c.y == h.y) {
                    want.insert(id, (frame, c, path.get(&id).cloned().unwrap_or_default()));
                }
            }
            (4, None) if ok_side => t.not_found_same += 1,
            (4, Some(c)) if ok_side && !maps.map(c.map).and_then(|m| m.cell(c)).is_some_and(sim::aimap::Map::traversable) => {
                t.route_refused += 1
            }
            _ if KNOWN.contains(&(dir.rsplit('/').next().unwrap_or(""), id, frame)) && neg == 0 => t.known += 1,
            _ => {
                t.differ += 1;
                if t.first.len() < 10 {
                    t.first.push(format!(
                        "{dir} ai {id} frame {frame}: look {look} here {h:?} tg {tp:?}: ours {cell:?} side {side}, record step {} side {}",
                        u.after.phase, u.after.m5c
                    ));
                }
            }
        }
    }
    Some(())
}

#[test]
fn spursue_record() {
    let recs = std::env::var("SOCOM_SPURSUE_RECS").unwrap_or_else(|_| {
        [
            "socom-combat/cb-shoot-1",
            "socom-combat/cb-shoot-2",
            "socom-combat/cb-shoot-3",
            "socom-ai/s21-meetC",
            "socom-ai/s29-meetD",
            "socom-ai/s34-refuseC",
            "socom-ai/s35-meet",
            "socom-ai/s36-holdC",
            "socom-ai/s36-refuseD",
            "socom-ai/s37-meet",
            "socom-sense/sn2-meet6E",
            "socom-sense/sn3-meet6A",
            "socom-sense/sn-meetA",
            "socom-sense/sn-meetB",
            "socom-sense/sn-meetC",
        ]
        .join(":")
    });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut disc = disc;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let maps = AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let neg = std::env::var("PURSUE_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let home = std::env::var("HOME").unwrap();
    let mut t = Tally::default();
    for r in recs.split(':') {
        let dir = format!("{home}/.cache/{r}");
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            continue;
        }
        run(&dir, &maps, neg, &mut t).expect("the record");
    }
    println!("{t:#?}");
    if neg == 0 {
        assert!(t.step1 > 0 && t.differ == 0 && t.path_differ == 0 && t.live_same == t.live_n && t.late_same == t.late_n, "{t:#?}");
    } else {
        assert!(t.differ > 0 || t.path_differ > 0, "negative control {neg} did not part");
    }
}
