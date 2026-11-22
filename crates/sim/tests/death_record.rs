//! Lane combat2: the death anim a killing hit throws a SEAL into (`sim::damage::DeathAnims`: damanim.rdr's tables,
//! func_005A0950's pick) held to the port's records cb-shoot-3 and cb-shoot-1 (SOCOM_CB_REC overrides): at every
//! UpdateHealth that kills (`[cb] U <id> <where> <type> .. alive 1 0`) the draw is the record's last `[rand]` from
//! the pick's call site (the port's 0x8440171: FindRandomDeathAnim's rand) before it, the stance the SEAL's last `[ai] <id> c`
//! line's `st` (GetStance: stand, crouch, prone), and the pick must be the top blend's anim the next `[cb] h` prints.
//! Negative controls: the draw ignored (the list's first), the next stance's table -- each must break a death.
mod common;

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_CB_REC")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/cb-shoot-3:{h}/.cache/socom-combat/cb-shoot-1"))
        .split(':')
        .map(str::to_string)
        .collect()
}

/// (id, where, the draw, the top anim after, the stance)
fn deaths(log: &str) -> Vec<(u32, usize, Option<i32>, i32, usize)> {
    let r = gamez::runlog::open(log).expect("the record");
    use std::io::BufRead;
    let mut out = vec![];
    let mut last_draw: Option<i32> = None;
    let mut open: Option<(u32, usize, Option<i32>)> = None;
    let mut stance: std::collections::HashMap<u32, (usize, i32)> = Default::default();
    for l in r.split(b'\n') {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        let t: Vec<&str> = l.split_whitespace().collect();
        if l.starts_with("[ai] ") && t.get(2) == Some(&"c") {
            if let Some(i) = t.iter().position(|w| *w == "st") {
                stance.insert(t[1].parse().unwrap(), (t[i + 1].parse().unwrap(), t[i + 3].parse().unwrap()));
            }
        } else if l.starts_with("[rand] 8440171 ") {
            last_draw = t[2].parse().ok();
        } else if l.starts_with("[cb] H ") {
            last_draw = None;
        } else if l.starts_with("[cb] U ") && t[t.len() - 2] == "1" && t[t.len() - 1] == "0" {
            open = Some((t[2].parse().unwrap(), t[3].parse().unwrap(), last_draw));
        } else if l.starts_with("[cb] h ")
            && let Some((id, w, d)) = open
            && t[2].parse::<u32>().unwrap() == id
        {
            let (st, top) = stance[&id];
            // (FindRandomDeathAnim's stance: GetStance -- stand, crouch, prone taken; a stance change's blend (17,
            // 19, 25) would pick by its fraction: not met)
            assert!(
                st < 3 && !matches!(top, 17 | 19 | 25),
                "SEAL {id}'s stance {st} (top {top}): not met"
            );
            out.push((id, w, d, t[t.len() - 1].parse().unwrap(), st));
            open = None;
        }
    }
    out
}

#[test]
fn death_record() {
    let recs: Vec<String> = recs()
        .into_iter()
        .filter(|d| gamez::runlog::exists(format!("{d}/run.log")))
        .collect();
    common::require_records("death_record", &recs.join(":"));
    if recs.is_empty() {
        return;
    }
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("motion");
    let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
    let rdr = gamez::chars::read_rdr(&mut files, b"damanim.rdr").expect("damanim.rdr");
    let da = sim::damage::DeathAnims::read(&rdr, &|n| sets.type_named(n).unwrap_or(-1));
    for (l, row) in da.death.iter().enumerate() {
        println!("  deathanim[{l}]: stand {:?} crouch {:?} prone {:?}", row[0], row[1], row[2]);
    }
    let mut all = vec![];
    for d in &recs {
        let ds = deaths(&format!("{d}/run.log"));
        println!("  {d}: {} deaths {:?}", ds.len(), ds);
        all.extend(ds);
    }
    assert!(!all.is_empty());
    let run = |ctl: u8| {
        all.iter()
            .filter(|(id, w, d, top, st)| {
                let mut once = d.map(|v| if ctl == 1 { 0 } else { v });
                let mut r = || once.take().expect("a draw the record lacks");
                let st = if ctl == 2 { (*st + 1) % 3 } else { *st };
                // (ids 3-5 are the player's teammates in m51's records: none of them dies here)
                assert!(*id >= 6, "a teammate's death (its table) not in the records");
                da.pick_death(*w, st, false, &mut r).ok() == Some(*top)
            })
            .count()
    };
    let ok = run(0);
    println!("  {ok} of {} deaths: the record's anim", all.len());
    assert_eq!(ok, all.len());
    for c in [1u8, 2] {
        let n = run(c);
        println!("  control {c}: {n} of {}", all.len());
        assert!(n < all.len(), "control {c} must break a death");
    }
}
