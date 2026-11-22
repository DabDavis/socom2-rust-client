//! Lane ai10: the follow's step 4 with the player as the master -- the hide cell (`func_00559580` over
//! `CountMapTravelDir`, `sim::hide::best_dir`) and SetHideLook's look (`CSealUnit::GetMyLookDir` then
//! `func_00559580` over `CountMapVisDir`) -- held to the port's `[ai] <id> F` lines (the step in 4, the step out
//! 5 or 7, m_c4, m_6c, m_7c), the `l D` look line the Tick wrote (SetLookDirW(AIL_NORMAL, the map direction)) and
//! the next `g` line's goal (SetGoalPos(3, the cell, 5): the cell's centre). Fed: the follower's cell (the
//! last `p` line's `here`: m_mapLocValid), the master's cell (m_c0) and formation direction (m_b0) off the F
//! line. m_aware_counter is not traced: taken 0 (every step-4 frame of the meets is that answer's: 17 of 23
//! would part with it non-zero).
//! The squad (GetMyLookDir's): CreateSinglePlayerUnits' -- unit 2 (able: the player first, so its front) and
//! unit 3 (bravo: the first SEAL of the entity list its front), m_follow_source the player for both
//! (FT_COMMAND 6 to alpha, passed to its sub-units), m_a4 clear. HIDE_NEG=1: the back direction not negated
//! (the hide cell searched toward the master's facing); HIDE_NEG=2: the squad's turn left out.
use sim::aimap::{AiMaps, Loc};
use sim::{follow, hide};
use std::collections::BTreeMap;
use std::io::BufRead;

#[derive(Default, Debug)]
struct Tally {
    step4: usize,
    same: BTreeMap<&'static str, usize>,
    diff: BTreeMap<&'static str, usize>,
    first: BTreeMap<&'static str, String>,
    aware_matter: usize,
    refused: BTreeMap<String, usize>,
    looks_by_id: BTreeMap<u32, BTreeMap<String, usize>>,
}

impl Tally {
    fn check(&mut self, k: &'static str, ok: bool, what: impl FnOnce() -> String) {
        if ok {
            *self.same.entry(k).or_default() += 1;
        } else {
            *self.diff.entry(k).or_default() += 1;
            let w = what();
            if std::env::var("HIDE_VERBOSE").is_ok() && self.diff[k] <= 8 {
                println!("{k}: {w}");
            }
            self.first.entry(k).or_insert(w);
        }
    }
}

/// The follower's squad by its id: the record's SEAL ids are the entity list's order (the player 2, then
/// able2 3, bravo1 4, bravo2 5 -- m51's mission file order; ids above are enemies, never a player's followers).
fn unit_of(id: u32) -> Option<hide::UnitLook> {
    let (unit_num, front) = match id {
        3 => (2, false),
        4 => (3, true),
        5 => (3, false),
        _ => return None,
    };
    Some(hide::UnitLook { set: None, source_player: true, unit_num, front, size: 2 })
}

/// The hide cell as step 4 computes it: `to` and whether it moved.
fn hide_cell(maps: &AiMaps, c: &hide::Consts, at: Loc, mloc: Loc, b0: [f32; 3], aware0: bool, neg: u32) -> Result<Loc, &'static str> {
    let mut to = at;
    if aware0 && at.map == mloc.map {
        let back = if neg == 1 { b0 } else { [-b0[0], -b0[1], -b0[2]] };
        if let Some((_, out, found)) = hide::best_dir(maps, at, Some(back), 0xd0003, c.search, c.order, c.slack)? {
            to = out;
            let kind = maps.map(to.map).and_then(|m| m.cell(to)).is_some_and(sim::followtick::kind_ok);
            if !kind {
                let d = |a: Loc, b: Loc| (a.x as i32 - b.x as i32).abs() + (a.y as i32 - b.y as i32).abs();
                if !(found < c.few as i32) || d(at, mloc) > d(to, mloc) {
                    to = at;
                }
            }
        }
    }
    Ok(to)
}

fn run(dir: &str, maps: &AiMaps, c: &hide::Consts, neg: u32) -> Option<Tally> {
    let r = gamez::runlog::open(format!("{dir}/run.log")).ok()?;
    let mut t = Tally::default();
    let mut here: BTreeMap<u32, u32> = BTreeMap::new();
    let mut last_m6c: BTreeMap<u32, u32> = BTreeMap::new();
    let mut look_mode: BTreeMap<u32, i32> = BTreeMap::new();
    // Moving(ai) as the last g line (PreTick's return, before the Tick) left it
    let mut moving: BTreeMap<u32, (bool, u32)> = BTreeMap::new();
    // the look lines since each SEAL's last F line
    let mut looks: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    // a goal to see on the SEAL's next g line: (frame text, the cell)
    let mut want_goal: BTreeMap<u32, (String, Loc)> = BTreeMap::new();
    let mut frame = 0usize;
    for line in r.split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if line.starts_with("[sim] F ") {
            frame += 1;
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let tk: Vec<&str> = rest.split_whitespace().collect();
        if tk.len() < 3 {
            continue;
        }
        let Ok(id) = tk[0].parse::<u32>() else { continue };
        match tk[1] {
            "p" => {
                if let Some(g) = sim::ai::group(&tk[2..]) {
                    here.insert(id, g.here);
                    look_mode.insert(id, g.look_mode);
                }
                continue;
            }
            "L" => {
                // lane ai11: func_00556370's record after (PreTick's, before the Tick reads the stamp)
                if let (Some(l), Some(m)) = (sim::tick::parse_l(&tk[2..]), moving.get_mut(&id)) {
                    m.1 = l.after.level as u32 | (m.1 & !0xff);
                }
                continue;
            }
            "g" => {
                let gg = sim::ai::group(&tk[2..]);
                if let Some(g) = &gg {
                    moving.insert(id, (g.goal_type == 3 && (g.pos_valid || g.dir_valid), g.stamp));
                }
                if let Some((at, cell)) = want_goal.remove(&id)
                    && let Some(g) = gg
                {
                    let ctr = maps.cell_center(cell);
                    t.check("goal", g.goal_type == 3 && ctr.is_some_and(|p| p.map(f32::to_bits) == g.goal_pos.map(f32::to_bits)), || {
                        format!("{at}: goal ours {cell:?} {ctr:?} line {} {:?}", g.goal_type, g.goal_pos)
                    });
                }
                continue;
            }
            "l" => {
                if tk[2] == "D" && tk[3] == "0" {
                    if let Ok(d) = tk[4].parse::<u32>() {
                        looks.entry(id).or_default().push(d);
                    }
                }
                continue;
            }
            "F" => {}
            _ => continue,
        }
        let Some(f) = follow::parse_f(&tk[2..]) else { continue };
        let seen_looks = looks.remove(&id).unwrap_or_default();
        let prev6c = last_m6c.insert(id, f.m6c);
        if f.master == 2 && f.step_in == 5 && (f.step_out == 5 || f.step_out == 7) {
            // step 5: on while Moving -- m_7c 1 with the alert stamp clear, else ClearGoal(3) and m_7c 0 -- else to 7
            // with m_6c bit 1 and m_80 cleared (HideCheck's reset to 0 not traced: those frames left out)
            let (mv, stamp) = moving.get(&id).copied().unwrap_or((false, 0));
            let at = format!("{dir} frame {frame} seal {id} step 5->{}", f.step_out);
            // lane ai11: StampHas(m_stamp, ~0) reads CAiStamp's m_8, a byte (zseal.h): the alert's level, the stamp
            // word's low byte -- its upper bytes (0x40000000 on some) are the allocator's, not read. Set: ClearGoal(3)
            // and m_7c 0. (HIDE_NEG=3: the whole word tested.)
            let held = if std::env::var("HIDE_NEG").as_deref() == Ok("3") { stamp != 0 } else { stamp & 0xff != 0 };
            if mv && (f.fl[5] == 0 || held) {
                t.check("step5 stamp", (f.fl[5] == 0) == held, || format!("{at}: stamp {stamp:08x} m7c {}", f.fl[5]));
                continue;
            }
            if mv && f.step_out == 7 {
                *t.refused.entry("step 5: the goal gone between PreTick's g line and the Tick".into()).or_default() += 1;
                continue;
            }
            t.check("step5", (f.step_out == 5) == mv && (f.fl[5] == 1) == mv, || format!("{at}: moving {mv} m7c {}", f.fl[5]));
            if !mv {
                t.check("step5", f.m6c & 2 == 0 && f.m80 == 0.0, || format!("{at}: m6c {:x} m80 {}", f.m6c, f.m80));
            }
        }
        if f.master != 2 || f.step_in != 4 {
            continue;
        }
        t.step4 += 1;
        let at = format!("{dir} frame {frame} seal {id} step 4->{}", f.step_out);
        let Some(&h) = here.get(&id) else {
            *t.refused.entry("no p line".into()).or_default() += 1;
            continue;
        };
        let Some(unit) = unit_of(id) else {
            *t.refused.entry(format!("seal {id}: not a squad member known")).or_default() += 1;
            continue;
        };
        let atl = Loc::from_word(h);
        let mloc = Loc::from_word(f.mloc);
        // HideCheck left the step (the master moved off m_c8 by more than m_c4): not step 4's
        if f.step_out == 0 {
            *t.refused.entry("HideCheck's reset to step 0 (m_c8 not traced)".into()).or_default() += 1;
            continue;
        }
        // the look: SetHideLook ran once (HideCheck's) when m_6c bit 1 was clear and the mode allowed
        let prev6c = prev6c.unwrap_or(0);
        // LookAllowed(AIL_NORMAL): the mode on PreTick's entry (the p line's: nothing between it and the Tick
        // sets a look in these frames -- held by the lines themselves)
        let mode = look_mode.get(&id).copied().unwrap_or(0);
        if prev6c & 2 == 0 && mode > 0 {
            t.check("look", seen_looks.is_empty() && f.m6c & 2 == 0, || format!("{at}: look mode {mode}, lines {seen_looks:?}"));
        } else if prev6c & 2 == 0 {
            let d = if neg == 2 { f.fdir } else { hide::my_look_dir(&unit, f.fdir) };
            match hide::best_dir(maps, atl, Some(d), 0x40000, 10, c.order, c.slack) {
                Ok(Some((ours, _, _))) => {
                    *t.looks_by_id.entry(id).or_default().entry(format!("{ours}/{:?}", seen_looks)).or_default() += 1;
                    t.check("look", seen_looks == [ours], || format!("{at}: look ours {ours} lines {seen_looks:?}"));
                }
                Ok(None) => *t.refused.entry("the look: no map".into()).or_default() += 1,
                Err(e) => *t.refused.entry(e.into()).or_default() += 1,
            }
            t.check("m6c", f.m6c & 2 != 0, || format!("{at}: m6c {:x}", f.m6c));
        } else {
            t.check("look", seen_looks.is_empty(), || format!("{at}: a look set again {seen_looks:?}"));
        }
        // the hide cell, both ways of m_aware_counter
        let (a, b) = match (hide_cell(maps, c, atl, mloc, f.fdir, true, neg), hide_cell(maps, c, atl, mloc, f.fdir, false, neg)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                *t.refused.entry(e.into()).or_default() += 1;
                continue;
            }
        };
        let moved = |to: Loc| to.x != atl.x || to.y != atl.y;
        let line_moved = f.step_out == 5;
        // m_aware_counter taken 0 (no live enemy holds the follower aware): every step-4 frame of the meets is
        // that answer's -- counted where the other would part
        if moved(a) != moved(b) {
            t.aware_matter += 1;
        }
        let to = a;
        t.check("step", moved(to) == line_moved, || format!("{at}: ours moved {} to {to:?} from {atl:?}", moved(to)));
        t.check("c4", f.c4 == if moved(to) { c.reach } else { 1 }, || format!("{at}: c4 {}", f.c4));
        t.check("m7c", f.fl[5] == 1, || format!("{at}: m7c {}", f.fl[5]));
        if moved(to) && line_moved {
            want_goal.insert(id, (at, to));
        }
    }
    Some(t)
}

#[test]
fn follow_hide() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_HIDE_RECS").unwrap_or_else(|_| {
        ["s17-meetC", "s19-meetC", "s21-meetC", "s27-hideC", "s29-meetC", "s34-refuseC", "s35-meet", "s36-holdC"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let maps = AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let c = hide::Consts::new(&ovl.zsealetc).expect("the hide's words");
    println!("consts {c:?}");
    let neg = std::env::var("HIDE_NEG").ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let mut bad = vec![];
    let mut total = 0;
    for dir in recs.split(':') {
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        }
        let t = run(dir, &maps, &c, neg).expect("the record");
        println!("{dir}: {t:#?}");
        total += t.same.values().sum::<usize>();
        if !t.diff.is_empty() {
            bad.push(dir.to_string());
        }
    }
    if neg == 0 {
        assert!(bad.is_empty(), "differ: {bad:?}");
        assert!(total > 0, "nothing compared");
    } else {
        assert!(!bad.is_empty(), "negative control {neg} did not part");
    }
}
