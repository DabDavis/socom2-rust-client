//! Lane aibody11: the AI's route kept over a covering state and given back -- func_005558D0 (the script's SIGNAL_2
//! with m_bit3: [`sim::gotoai::route_save`]) at a main-stack `P + 18` over the script (`s 18 1`), and the script's
//! SIGNAL_3 at the `P - 18` back to it (func_005558A0: [`sim::gotoai::route_give_back`]) -- held to the records'
//! `[ai] <id> p` lines: the path at the push is the SEAL's last `p` line before it (count, last two points; the
//! state complete with points: a planning path shows none and makes no plan to give back), its m_mapLocValid the
//! line's `here`; at the pop the `here` of its last `p` line before it, and our path (count, last point, the one
//! before) is compared with the SEAL's next `p` line, with mode 3 when a plan came back. Points the line does not show
//! (a path of three or more) are stand-ins: only the same-cell arm reads none of them (the dozing SEAL does not move),
//! any other arm with hidden points is skipped and counted. The path between the push and the pop is the doze's: no
//! PathFollowTick runs, so the pop-time `p` line's path must be the push-time one (checked).
//! Records: rec25a (`~/.cache/socom-ai4/rec25a-ai.log`) and SOCOM_ROUTE_RECS' run.logs (colon-separated; default
//! the socom-ai meets and socom-sense's sn5 pair and ab8-pv). ROUTE_NEG=1: the bit-3 route ignored (func_00555820
//! only: the path left as it was) -- must part.
use sim::aimap::{AiMaps, Loc};
use sim::aipath;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
struct PLine {
    mode: u32,
    here: u32,
    count: usize,
    pts: Vec<(u32, u32, u32)>,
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
    let mut pts = vec![];
    for j in 0..count.min(2) {
        pts.push(pt(p + 2 + 3 * j)?);
    }
    Some(PLine { mode, here, count, pts })
}

/// The path a `p` line shows: complete with points (hidden ones stand-ins), the last two as shown.
fn path_of(p: &PLine) -> aipath::Path {
    let mut path = aipath::Path::default();
    if p.count > 0 {
        path.state = aipath::COMPLETE;
        let stand = sim::snake::Point { loc: Loc::from_word(0), width: 0, flags: 0 };
        path.points = vec![stand; p.count];
        for (j, &(w, wd, fl)) in p.pts.iter().enumerate() {
            path.points[p.count - 1 - j] = sim::snake::Point { loc: Loc::from_word(w), width: wd, flags: fl };
        }
    }
    path
}

fn view(path: &aipath::Path) -> (usize, Vec<(u32, u32, u32)>) {
    let n = path.points.len();
    (n, (0..n.min(2)).map(|j| path.points[n - 1 - j]).map(|q| (q.loc.word(), q.width, q.flags)).collect())
}

#[derive(Default, Debug)]
struct Tally {
    pops: usize,
    plans_back: usize,
    same: usize,
    diff: Vec<String>,
    skipped: BTreeMap<String, usize>,
}

fn run(log: &mut dyn std::io::BufRead, name: &str, maps: &AiMaps, neg: bool, t: &mut Tally) {
    let mut last_p: BTreeMap<u32, PLine> = BTreeMap::new();
    // a push over the script: the SEAL's follower with the route kept
    let mut saved: BTreeMap<u32, (sim::followai::Follower, PLine)> = BTreeMap::new();
    // a pop to the script: our follower after the give back, waiting for the next p line
    let mut pending: BTreeMap<u32, (sim::followai::Follower, u8)> = BTreeMap::new();
    let occupied = |_: Loc| false;
    let w = aipath::World { maps, occupied: &occupied };
    let mut buf = vec![];
    loop {
        buf.clear();
        if log.read_until(b'\n', &mut buf).unwrap_or(0) == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&buf);
        let l = l.trim_end();
        if !l.starts_with("[ai] ") {
            continue;
        }
        let tk: Vec<&str> = l.split(' ').collect();
        let Ok(id) = tk[1].parse::<u32>() else { continue };
        match tk.get(2) {
            Some(&"p") => {
                let Some(p) = parse_p(&tk) else { continue };
                if let Some((f, st)) = pending.remove(&id) {
                    t.pops += 1;
                    let ours = view(&f.path);
                    let theirs = (p.count, p.pts.clone());
                    let mode_ok = st != sim::gotoai::ROUTE_1 || p.mode == 3;
                    if ours == theirs && mode_ok {
                        t.same += 1;
                    } else {
                        t.diff.push(format!("{name} {id}: ours {ours:?} (route {st}) record {theirs:?} mode {}", p.mode));
                    }
                }
                last_p.insert(id, p);
            }
            Some(&"P") if tk.get(4) == Some(&"18") => {
                let stack: Vec<&str> = l.rsplit(" s ").next().unwrap_or("").split(' ').collect();
                match tk.get(3) {
                    Some(&"+") if stack == ["18", "1"] => {
                        let Some(p) = last_p.get(&id).cloned() else {
                            *t.skipped.entry("push: no p line before".into()).or_default() += 1;
                            continue;
                        };
                        let mut f = sim::gotoai::mover(Some(Loc::from_word(p.here)));
                        f.path = path_of(&p);
                        if !neg {
                            sim::gotoai::route_save(&w, &mut f).expect("route_save");
                        }
                        saved.insert(id, (f, p));
                    }
                    Some(&"-") if stack == ["1"] => {
                        let Some((mut f, at_push)) = saved.remove(&id) else {
                            *t.skipped.entry("pop: no push seen".into()).or_default() += 1;
                            continue;
                        };
                        let Some(p) = last_p.get(&id).cloned() else { continue };
                        if (p.count, &p.pts) != (at_push.count, &at_push.pts) {
                            *t.skipped.entry("the path moved over the doze".into()).or_default() += 1;
                            continue;
                        }
                        f.here = Some(Loc::from_word(p.here));
                        let same_cell = p.here & 0x3ffffff == at_push.here & 0x3ffffff;
                        if !same_cell && p.count > 2 {
                            *t.skipped.entry("moved, points hidden".into()).or_default() += 1;
                            continue;
                        }
                        let st = if neg { 0 } else { sim::gotoai::route_give_back(&w, &mut f).expect("route_give_back") };
                        if st == sim::gotoai::ROUTE_1 {
                            t.plans_back += 1;
                        }
                        pending.insert(id, (f, st));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[test]
fn route_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut recs = vec![format!("{home}/.cache/socom-ai4/rec25a-ai.log")];
    let dirs = std::env::var("SOCOM_ROUTE_RECS").unwrap_or_else(|_| {
        let mut v: Vec<String> = ["s17-meetC", "s17-meetD", "s21-meetC", "s29-meetC", "s35-meet", "s37-meet"].iter().map(|r| format!("{home}/.cache/socom-ai/{r}")).collect();
        v.extend(["sn5-meet6A", "sn5-shoot", "ab8-pv"].iter().map(|r| format!("{home}/.cache/socom-sense/{r}")));
        v.join(":")
    });
    recs.extend(dirs.split(':').filter(|d| !d.is_empty()).map(|d| format!("{d}/run.log")));
    let recs: Vec<String> = recs.into_iter().filter(|r| gamez::runlog::exists(r)).collect();
    if recs.is_empty() {
        assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "route_record: no record (SIM_ALLOW_SKIP=1 to skip)");
        println!("SKIP: no record");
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
    let neg = std::env::var("ROUTE_NEG").is_ok();
    let mut t = Tally::default();
    for r in &recs {
        let mut f = gamez::runlog::open(r).expect("the record");
        run(&mut f, r.rsplit('/').nth(1).unwrap_or(r), &maps, neg, &mut t);
    }
    for d in t.diff.iter().take(12) {
        println!("{d}");
    }
    println!("pops {} same {} differ {} (plans given back {}) skipped {:?}", t.pops, t.same, t.diff.len(), t.plans_back, t.skipped);
    assert!(t.pops > 0, "nothing compared");
    if neg {
        assert!(!t.diff.is_empty(), "the negative control did not part");
    } else {
        assert!(t.diff.is_empty(), "{} differ", t.diff.len());
    }
}
