//! Lane aigoto: ai::GOTO's route record-free ([`sim::gotoai::set_route`] on the planner) held to rec25a (socom-port
//! lane ai4's slice, `~/.cache/socom-ai4/rec25a-ai.log`, GOTO_REC to override). At each GOTO Begin (a block's first
//! tick, or its first after one done) of one cell (the task's packed word, TASK_CELL) the enemy's SetRoute runs from
//! its m_mapLocValid (the SEAL's last `[ai] <id> p` line's `here`) on a fresh controller path (DropRoute empties
//! whatever was there: an earlier plan's words are not read by a new one) with the basic planner (an enemy's
//! GetDefaultRouteType: m_restrained false), the occupied cells every AI SEAL's last `here` (the slice keeps no
//! `[ai] o` line: the player's cell is not among them -- counted where it could matter); the planner then ticks
//! (the scheduler's task between the walk and the next PreTick) and the SEAL's next `p` line is compared: mode 3,
//! the path's count, its last point (loc, width, flags) and the one before. Then func_005629B0 (`gotoai::path_free`)
//! on every GOTO tick against the `[fe] S` line's after view, with the path's state complete and its count the
//! SEAL's next `p` line's (the walk ticks after the AIs: nothing pops between it and the next PreTick) (the points are popped by the walk, which needs the body: ai_brain holds it on the meets).
//! GOTO_NEG=1: no cell occupied; GOTO_NEG=2: path_free from the state alone (m_9c ignored) -- each must part.
use sim::aimap::{AiMaps, Loc};
use sim::aipath;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
struct PathView {
    count: usize,
    last: Option<(u32, u32, u32)>,
    prev: Option<(u32, u32, u32)>,
}

#[derive(Clone, Debug, Default)]
struct PLine {
    mode: u32,
    here: u32,
    path: PathView,
}

fn hexw(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}

fn parse_p(t: &[&str]) -> Option<PLine> {
    let at = |k: &str| t.iter().position(|x| *x == k);
    let mode = t.get(at("mode")? + 1)?.parse().ok()?;
    let here = hexw(t.get(at("here")? + 1)?)?;
    let p = at("path")?;
    let count: usize = t.get(p + 1)?.parse().ok()?;
    let pt = |k: usize| -> Option<(u32, u32, u32)> { Some((hexw(t.get(k)?)?, t.get(k + 1)?.parse().ok()?, t.get(k + 2)?.parse().ok()?)) };
    let last = if count >= 1 { pt(p + 2) } else { None };
    let prev = if count >= 2 { pt(p + 5) } else { None };
    Some(PLine { mode, here, path: PathView { count, last, prev } })
}

fn task_cell(w: u32) -> Loc {
    Loc { map: w >> 26, x: w >> 13 & 0x1fff, y: w & 0x1fff }
}

#[derive(Default, Debug)]
struct Tally {
    begins: usize,
    plans: usize,
    same: BTreeMap<&'static str, usize>,
    diff: BTreeMap<&'static str, usize>,
    first: BTreeMap<&'static str, String>,
    skipped: BTreeMap<String, usize>,
    frees: usize,
}

impl Tally {
    fn check(&mut self, k: &'static str, ok: bool, what: impl FnOnce() -> String) {
        if ok {
            *self.same.entry(k).or_default() += 1;
        } else {
            *self.diff.entry(k).or_default() += 1;
            let s = what();
            if std::env::var("GOTO_VERBOSE").is_ok() && self.diff[k] <= 8 {
                println!("{k}: {s}");
            }
            self.first.entry(k).or_insert(s);
        }
    }
}

fn run(log: &str, maps: &AiMaps, c: &aipath::Consts, neg: u32) -> Tally {
    let mut t = Tally::default();
    let mut last_p: BTreeMap<u32, PLine> = BTreeMap::new();
    // the GOTO blocks' last done word, by (anim, n)
    let mut done: BTreeMap<(String, String), bool> = BTreeMap::new();
    // pending plans: the SEAL's id -> (our path, the start)
    let mut pending: BTreeMap<u32, (aipath::Path, Loc)> = BTreeMap::new();
    let mut frees: BTreeMap<u32, Vec<(i32, bool)>> = BTreeMap::new();
    let lines: Vec<&str> = log.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let tk: Vec<&str> = l.split(' ').collect();
        if l.starts_with("[ai] ") && tk.get(2) == Some(&"p") {
            let Ok(id) = tk[1].parse::<u32>() else {
                i += 1;
                continue;
            };
            if let Some(p) = parse_p(&tk) {
                // the GOTO ticks since the last p line: their path's count is this PreTick's head (nothing pops between
                // the walk's tick and the next PreTick)
                for (a_held, neg2) in frees.remove(&id).unwrap_or_default() {
                    let mut path = aipath::Path { state: aipath::COMPLETE, ..Default::default() };
                    path.points = vec![sim::snake::Point { loc: Loc { map: 0, x: 0, y: 0 }, width: 0, flags: 0 }; p.path.count];
                    let ours = if neg2 { false } else { sim::gotoai::path_free(&path) };
                    t.frees += 1;
                    t.check("path free", ours == !(a_held == 1), || format!("{id}: count {} held {a_held}", p.path.count));
                }
                if let Some((path, start)) = pending.remove(&id) {
                    t.plans += 1;
                    let ours = PathView {
                        count: path.points.len(),
                        last: path.points.last().map(|q| (q.loc.word(), q.width as u32, q.flags as u32)),
                        prev: (path.points.len() >= 2).then(|| {
                            let q = path.points[path.points.len() - 2];
                            (q.loc.word(), q.width as u32, q.flags as u32)
                        }),
                    };
                    t.check("mode 3", p.mode == 3, || format!("{id}: mode {}", p.mode));
                    // the Informant (22) plans beside the player at its meet (rec25a's pad walks the player there): the
                    // player's cell is not in the slice -- its plan is counted apart (GOTO_OCC=185,309 holds it: the
                    // one cell that, taken occupied, makes it agree -- the player's, by every other SEAL's being in)
                    let k = if id == 22 && std::env::var("GOTO_OCC").is_err() { "plan beside the player (its cell not in the slice)" } else { "plan" };
                    if k != "plan" {
                        *t.skipped.entry(format!("{k}: {}", if ours == p.path { "same" } else { "differs" })).or_default() += 1;
                        last_p.insert(id, p);
                        i += 1;
                        continue;
                    }
                    t.check("plan", ours == p.path, || format!("{id} from {start:?}: ours {ours:?}, the record's {:?} (state {})", p.path, path.state));
                }
                last_p.insert(id, p);
            }
        } else if l.starts_with("[fe] C ") && tk.get(6) == Some(&"GOTO") {
            let key = (tk[2].to_string(), tk[3].to_string());
            let was_done = done.get(&key).copied().unwrap_or(true);
            done.insert(key, tk.get(7) == Some(&"1"));
            let s = lines.get(i + 1).copied().unwrap_or("");
            let r = lines.get(i + 2).copied().unwrap_or("");
            let st: Vec<&str> = s.split(' ').collect();
            let id: i64 = st.get(2).and_then(|x| x.parse().ok()).unwrap_or(-1);
            if !s.starts_with("[fe] S ") || id < 0 {
                i += 1;
                continue;
            }
            let id = id as u32;
            let words: Vec<u32> = r.split(" | ").nth(1).map(|w| w.split(' ').filter_map(hexw).collect()).unwrap_or_default();
            // func_005629B0 on every tick against the S line's after view (state, held)
            if let Some(ai) = st.iter().rposition(|x| *x == "a") {
                let a_st: i32 = st.get(ai + 1).and_then(|x| x.parse().ok()).unwrap_or(-9);
                let a_held: i32 = st.get(ai + 2).and_then(|x| x.parse().ok()).unwrap_or(-9);
                if a_st == aipath::COMPLETE {
                    frees.entry(id).or_default().push((a_held, neg == 2));
                }
            }
            if !was_done || words.len() < 5 {
                i += 1;
                continue;
            }
            t.begins += 1;
            let bits = words[3] & 0xffff;
            let n = (bits >> 2 & 0xff) as usize;
            let (waypts, region, teleport) = (bits & 0x4000 != 0, bits & 0x8000 != 0, words[3] >> 16 & 1 != 0);
            if n != 1 || region || teleport || waypts {
                *t.skipped.entry(format!("n {n} waypts {waypts} region {region} teleport {teleport}")).or_default() += 1;
                i += 1;
                continue;
            }
            let Some(p) = last_p.get(&id) else {
                *t.skipped.entry("no p line before".into()).or_default() += 1;
                i += 1;
                continue;
            };
            let start = Loc::from_word(p.here);
            let mut occ: Vec<Loc> = if neg == 1 { vec![] } else { last_p.values().map(|q| Loc::from_word(q.here)).collect() };
            // GOTO_OCC=x,y: a cell taken occupied besides (the player's, which the slice does not carry)
            if let Some((x, y)) = std::env::var("GOTO_OCC").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0)))) {
                occ.push(Loc { map: 0, x, y });
            }
            let occupied = |l: Loc| occ.contains(&l);
            let w = aipath::World { maps, occupied: &occupied };
            let mut f = sim::gotoai::mover(Some(start));
            let goal = task_cell(words[4]);
            match sim::gotoai::set_route(c, &w, &mut f, &[goal], aipath::PATH_BASIC) {
                Ok(true) => {
                    let mut k = 0;
                    while f.path.is_planning() && k < 8 {
                        if let Err(e) = aipath::tick_planner(c, &w, &mut f.path) {
                            *t.skipped.entry(format!("the planner: {e}")).or_default() += 1;
                            break;
                        }
                        k += 1;
                    }
                    if k > 1 {
                        *t.skipped.entry("planned over more than one tick (compared at the next p line all the same)".into()).or_default() += 1;
                    }
                    pending.insert(id, (f.path, start));
                }
                Ok(false) => *t.skipped.entry("SetRoute false".into()).or_default() += 1,
                Err(e) => *t.skipped.entry(format!("SetRoute: {e}")).or_default() += 1,
            }
        }
        i += 1;
    }
    t
}

#[test]
fn goto_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let rec = std::env::var("GOTO_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-ai4/rec25a-ai.log"));
    if !gamez::runlog::exists(&rec) {
        assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{rec}: missing (SIM_ALLOW_SKIP=1 to skip)");
        println!("SKIP: {rec}");
        return;
    }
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
    let c = aipath::Consts::new(&ovl.zsealetc).expect("the planners' tunings");
    let neg = std::env::var("GOTO_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let log = String::from_utf8(gamez::runlog::read(&rec).expect("the record")).expect("utf-8");
    let t = run(&log, &maps, &c, neg);
    println!("{t:#?}");
    assert!(t.plans > 0 && t.frees > 0, "nothing compared");
    if neg == 0 {
        assert!(t.diff.is_empty(), "differ: {:?}", t.first);
    } else {
        assert!(!t.diff.is_empty(), "negative control {neg} did not part");
    }
}
