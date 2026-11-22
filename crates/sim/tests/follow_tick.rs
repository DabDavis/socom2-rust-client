//! Lane ai8: the follow's Tick up to its steps ([`sim::followtick::front`]) and the master's snake path
//! ([`sim::snake`]) computed record-free and held to the port's `[ai] <id> F` lines (socom-port lane S12's
//! trace, PLAT_AI_TRACE=1): every follower's m_75/m_76/m_78/m_7a, the goal's cell, point and distance, and the
//! master's snake path after each Tick (state, points, m_length, m_snake_len). Fed: the master's place, velocity,
//! formation direction and cell (the F line's `m` group), the follower's place (`s`) and cell (the `p` line's
//! `here`), the follow's offset and range (`off`: SetFormation's, read once at the push). The follower's
//! m_aware_counter is not traced: the goal is computed both ways and the frames where it matters counted.
//! SOCOM_FOLLOW_TICK_RECS (default ai_brain's meets). Records missing fail unless SIM_ALLOW_SKIP=1.
use sim::aimap::{AiMaps, Loc};
use sim::{follow, followtick, snake};
use std::collections::BTreeMap;
use std::io::BufRead;

#[derive(Default, Debug)]
struct Tally {
    lines: usize,
    starts: usize,
    goals: usize,
    same: BTreeMap<&'static str, usize>,
    diff: BTreeMap<&'static str, usize>,
    first: BTreeMap<&'static str, String>,
    kinds_matter: usize,
    kinds_free: usize,
    /// of kinds_matter, the frames the record's goal is the aware one's (m_aware_counter non-zero)
    kinds_aware: usize,
    repush: usize,
    refused: BTreeMap<String, usize>,
    snake_add_err: usize,
    /// lane aigoto2: the lines whose master is an AI SEAL
    ai_master: usize,
}

/// FOLLOW_TICK_NEG=4: the goal's lead from the F line's normalised velocity (the old feed)
fn neg_velw() -> bool {
    std::env::var("FOLLOW_TICK_NEG").is_ok_and(|v| v == "4")
}

/// FOLLOW_TICK_NEG=3: the stack's pops ignored (no suspension's teleport, no follower let go)
fn neg_suspend() -> bool {
    std::env::var("FOLLOW_TICK_NEG").is_ok_and(|v| v == "3")
}

impl Tally {
    fn check(&mut self, k: &'static str, ok: bool, what: impl FnOnce() -> String) {
        if ok {
            *self.same.entry(k).or_default() += 1;
        } else {
            *self.diff.entry(k).or_default() += 1;
            let n = self.diff[k];
            if n <= 6 && std::env::var("FT_VERBOSE").is_ok() {
                println!("{k}: {}", what());
            } else {
                self.first.entry(k).or_insert_with(what);
            }
        }
    }
}

/// `neg`: 0 none; 1 the snake's new points ignored (the master's cell never added); 2 the formation's side
/// the other way (m_5c[1] negated).
fn run(dir: &str, maps: &AiMaps, c: &followtick::Consts, neg: u32) -> Option<Tally> {
    let r = gamez::runlog::open(format!("{dir}/run.log")).ok()?;
    let mut t = Tally::default();
    let mut snakes: BTreeMap<u32, (snake::Snake, u32)> = BTreeMap::new();
    // lane aigoto2: an AI master's m_snake_path (SetSnakePathUpdate's switch: on by the follower's
    // UpdateFollowParams, off by the master's InvalidateFollowParams once its m_followers is 0) and its
    // followers (SetFollowMaster at the push; SIGNAL_1's SetFollowMaster(0) when the follow pops)
    let mut snake_on: BTreeMap<u32, bool> = BTreeMap::new();
    let mut follows: BTreeMap<u32, u32> = BTreeMap::new();
    let mut velw: BTreeMap<u32, [f32; 3]> = BTreeMap::new();
    let mut followers: BTreeMap<u32, i32> = BTreeMap::new();
    let mut states: BTreeMap<u32, followtick::State> = BTreeMap::new();
    let mut here: BTreeMap<u32, u32> = BTreeMap::new();
    let mut frame = 0usize;
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if line.starts_with("[sim] F ") {
            frame += 1;
            continue;
        }
        // lane aigoto2: the master's m_velW as its body's first pass of the frame left it (`[sim] a` the
        // player's, `[ai] <id> a` an AI's): the goal's lead reads master->m_velW itself, the F line's `m`
        // group only its normalised copy (m_98) and length (m_bc)
        if let Some((id, rest)) = line.strip_prefix("[sim] a pos ").map(|r| (2u32, r)).or_else(|| {
            let r = line.strip_prefix("[ai] ")?;
            let (id, r) = r.split_once(' ')?;
            Some((id.parse().ok()?, r.strip_prefix("a pos ")?))
        }) {
            let v: Vec<&str> = rest.split_whitespace().collect();
            if v.get(3) == Some(&"velW") {
                let f = |i: usize| v.get(i).and_then(|x| sim::record::hexf(x));
                if let (Some(x), Some(y), Some(z)) = (f(4), f(5), f(6)) {
                    velw.insert(id, [x, y, z]);
                }
            }
            continue;
        }
        // the master's moves: UpdateAiMapLoc's SetOccupied(valid, loc, id) (`[ai] o <id> <from> <to>`) right after
        // its AddSnakePoint(loc, 5, 0) (no jump's fall in these records: m_bit14's flag 8 not traced)
        if let Some(rest) = line.strip_prefix("[ai] o ") {
            let o: Vec<&str> = rest.split_whitespace().collect();
            if let (Some(id), Some(to)) = (o.first().and_then(|x| x.parse::<u32>().ok()), o.get(2).and_then(|x| u32::from_str_radix(x, 16).ok()))
                && snake_on.get(&id).copied().unwrap_or(true)
                && let Some(e) = snakes.get_mut(&id)
            {
                e.1 = to;
                if neg != 1 && e.0.add_point(maps, Loc::from_word(to), 5, 0).is_err() {
                    t.snake_add_err += 1;
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let tk: Vec<&str> = rest.split_whitespace().collect();
        if tk.len() < 3 {
            continue;
        }
        let Ok(id) = tk[0].parse::<u32>() else { continue };
        // lane aigoto2: the stack's pops. CAiSSuspended::OnSignal(SIGNAL_1) on leaving teleports the SEAL to its
        // kept place (TeleportTo: func_00525200 resets its m_snakePath -- an AI master's snake emptied after
        // a suspension); a follow popped (SIGNAL_1: SetFollowMaster(0)) lets its master go
        if tk[1] == "P" && tk[2] == "-" && !neg_suspend() {
            if tk[3] == "18"
                && let Some(e) = snakes.get_mut(&id)
            {
                e.0.clear();
            }
            if tk[3] == "9"
                && let Some(m) = follows.remove(&id)
            {
                let n = followers.entry(m).or_default();
                *n -= 1;
                if *n <= 0
                    && m != 2
                    && let Some(e) = snakes.get_mut(&m)
                {
                    // the master's next PreTick: InvalidateFollowParams, SetSnakePathUpdate(false, 50)
                    let on = snake_on.entry(m).or_insert(true);
                    e.0.set_update(on, false, 50);
                }
            }
            continue;
        }
        if tk[1] == "p" {
            if let Some(g) = sim::ai::group(&tk[2..]) {
                here.insert(id, g.here);
            }
            continue;
        }
        if tk[1] != "F" {
            continue;
        }
        let Some(f) = follow::parse_f(&tk[2..]) else { continue };
        let Some(sn) = f.snake else { continue };
        t.lines += 1;
        // lane aigoto2: an AI master's snake as the player's -- InvalidateFollowParams leaves it while the master
        // has a follower (SetFollowMaster's count), the follower's UpdateFollowParams turns it on (75)
        if f.master != 2 {
            t.ai_master += 1;
        }
        if follows.insert(id, f.master) != Some(f.master) {
            *followers.entry(f.master).or_default() += 1;
        }
        {
            let on = snake_on.entry(f.master).or_insert(false);
            if let Some(e) = snakes.get_mut(&f.master) {
                e.0.set_update(on, true, 75);
            } else {
                *on = true;
            }
        }
        // the master's snake: seeded from the first line that shows one point (its cell the master's), then each
        // change of the master's cell added (UpdateAiMapLoc's AddSnakePoint(loc, 5, 0): no jump's fall traced)
        let e = snakes.entry(f.master).or_insert_with(|| {
            let mut s = snake::Snake::default();
            let mut on = false;
            s.set_update(&mut on, true, sn.3);
            if sn.1 == 1 {
                let _ = s.add_point(maps, Loc::from_word(f.mloc), 5, 0);
            }
            (s, f.mloc)
        });
        if e.1 != f.mloc {
            *t.refused.entry("the master's cell not the last o line's".into()).or_default() += 1;
        }
        let st = states.entry(id).or_insert_with(|| followtick::State::pushed(f.off, f.m68));
        // a follow pushed again (SIGNAL_0: m_76 set) -- the push is the stack's, fed
        if f.fl[1] != 0 && !st.m76 {
            t.repush += 1;
            *st = followtick::State::pushed(f.off, f.m68);
        }
        st.off = f.off;
        st.m68 = f.m68;
        let Some(&sloc) = here.get(&id) else {
            *t.refused.entry("no p line before the F line".into()).or_default() += 1;
            continue;
        };
        let inp = |free| followtick::In {
            mpos: f.mpos,
            mvel: if neg_velw() { f.mvel } else { velw.get(&f.master).copied().unwrap_or(f.mvel) },
            fdir: f.fdir,
            mloc: f.mloc,
            spos: f.spos,
            sloc,
            free_navy_seal: free,
            team: 0,
            point_mode: false,
        };
        let snake = &mut e.0;
        if neg == 2 {
            // the formation's side the other way (the side count negated)
            st.off[1] = -st.off[1];
        }
        // the goal both ways (m_aware_counter not traced)
        let (mut s1, mut k1) = (st.clone(), snake.clone());
        let r1 = followtick::front(c, maps, &mut s1, &mut k1, &inp(true));
        let (mut s0, mut k0) = (st.clone(), snake.clone());
        let r0 = followtick::front(c, maps, &mut s0, &mut k0, &inp(false));
        let (s2, k2, r2) = if s1 == s0 && r1 == r0 {
            t.kinds_free += 1;
            (s1, k1, r1)
        } else {
            t.kinds_matter += 1;
            let ok1 = s1.goal_loc == f.goal_loc;
            if !ok1 {
                t.kinds_aware += 1;
            }
            if ok1 { (s1, k1, r1) } else { (s0, k0, r0) }
        };
        *st = s2;
        *snake = k2;
        match &r2 {
            Ok(followtick::Front::Start) => t.starts += 1,
            Ok(_) => t.goals += 1,
            Err(e) => *t.refused.entry(e.to_string()).or_default() += 1,
        }
        let at = format!("{dir} frame {frame} seal {id} master {} step {}->{}", f.master, f.step_in, f.step_out);
        let b = |x: bool| x as u8;
        t.check("m76", b(st.m76) == f.fl[1], || format!("{at}: m76 ours {} line {}", st.m76, f.fl[1]));
        t.check("snake", (snake.state, snake.points.len() as u32, snake.length.to_bits(), snake.snake_len) == (sn.0, sn.1, sn.2.to_bits(), sn.3), || {
            format!("{at}: snake ours {} {} {} {} line {:?}", snake.state, snake.points.len(), snake.length, snake.snake_len, sn)
        });
        if !st.m76 {
            t.check("m75", b(st.m75) == f.fl[0], || format!("{at}: m75 ours {} line {}", st.m75, f.fl[0]));
            t.check("m78", b(st.m78) == f.fl[2], || format!("{at}: m78 ours {} line {}", st.m78, f.fl[2]));
            t.check("m7a", b(st.m7a) == f.fl[4], || format!("{at}: m7a ours {} line {}", st.m7a, f.fl[4]));
            t.check("goal_loc", st.goal_loc == f.goal_loc, || format!("{at}: goal loc ours {:x} line {:x}", st.goal_loc, f.goal_loc));
            t.check("goal", st.goal.map(f32::to_bits) == f.goal.map(f32::to_bits), || format!("{at}: goal ours {:?} line {:?}", st.goal, f.goal));
            t.check("dist_goal", st.dist_goal.to_bits() == f.dist_goal.to_bits(), || format!("{at}: m_114 ours {} line {}", st.dist_goal, f.dist_goal));
        }
    }
    Some(t)
}

#[test]
fn follow_tick() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_FOLLOW_TICK_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s19-meetC", "s21-meetC", "s27-hideC", "s29-meetC", "s34-refuseC", "s35-meet", "s36-holdC"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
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
    let c = followtick::Consts::new(&ovl.zsealetc).expect("the follow's tunings");
    println!("consts {c:?}");
    let neg = std::env::var("FOLLOW_TICK_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let mut bad = vec![];
    for dir in recs.split(':') {
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        }
        let t = run(dir, &maps, &c, neg).expect("the record");
        println!("{dir}: {t:#?}");
        if !t.diff.is_empty() {
            bad.push(dir.to_string());
        }
    }
    if neg == 0 {
        assert!(bad.is_empty(), "differ: {bad:?}");
    } else {
        assert!(!bad.is_empty(), "negative control {neg} did not part");
    }
}
