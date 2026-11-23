//! Lane aibody18: SetHideLook's write on the carried look words ([`sim::follow::hide_look_set`]: SetLookDirW(AIL_NORMAL,
//! the map direction) with its SetDefaultLookParams draws, then ModifyLookFlags(5, 0)) held to the meets' Navy
//! followers: every `[ai] <id> l D 0 <dir>` (depth 0) followed by that SEAL's `l M -2 5 0` -- the pair run from the D
//! line's words before with its draws, ours against the M line's words after, bit for bit; LookAllowed(AIL_NORMAL)
//! (the mode before at most 0) on each. Negative control: the ModifyLookFlags left out (the flags then differ).
//! SOCOM_FOLLOW_LOOK_RECS (default the ai_brain meets). Records missing fail unless SIM_ALLOW_SKIP=1.
use sim::goal::{self, Call, Draws, LookOp};

#[test]
fn hide_look_pairs() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_FOLLOW_LOOK_RECS").unwrap_or_else(|_| {
        ["s19-meetC", "s19-meetD", "s21-meetC", "s21-meetD", "s27-hideC", "s27-hideD", "s29-meetC", "s29-meetD"]
            .map(|r| format!("{home}/.cache/socom-ai/{r}"))
            .join(":")
    });
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let k = goal::LookConsts::new(&ovl.zsealetc).expect("the look's constants");
    let (mut pairs, mut same, mut neg, mut allowed, mut lone) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut first: Option<String> = None;
    let mut ran = 0;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            assert!(std::env::var("SIM_ALLOW_SKIP").is_ok(), "{dir}: no run.log (SIM_ALLOW_SKIP=1 to skip)");
            println!("SKIP: {dir}");
            continue;
        };
        ran += 1;
        let rec = goal::parse(&String::from_utf8_lossy(&log));
        let mut n = 0;
        // each SEAL's pending D 0 (its words before, its draws)
        let mut open: std::collections::BTreeMap<u32, (goal::Look, Vec<i32>, usize)> = Default::default();
        for c in &rec.calls {
            let Call::Look { op, look, before, after, draws, .. } = &c.call else { continue };
            if !(3..=5).contains(&c.id) {
                continue;
            }
            match op {
                LookOp::DirMap { dir } if *look == 0 && c.depth == 0 => {
                    if open.insert(c.id, (*before, draws.clone(), *dir as usize)).is_some() {
                        lone += 1;
                    }
                }
                LookOp::Modify { set: 5, clear: 0 } => {
                    let Some((b, d, dirn)) = open.remove(&c.id) else { continue };
                    pairs += 1;
                    n += 1;
                    allowed += (b.mode as i32 <= sim::follow::AIL_NORMAL) as usize;
                    let mut l = b;
                    let mut dr = Draws { v: &d, used: 0 };
                    let r = sim::follow::hide_look_set(&mut l, &k, dirn as u32, &mut dr);
                    if r == Ok(true) && l.words() == after.words() && dr.used == d.len() {
                        same += 1;
                    } else if first.is_none() {
                        first = Some(format!("{dir} frame {} seal {}: {r:?} ours {l:?}, the port's {after:?}", c.frame, c.id));
                    }
                    // negative control: the ModifyLookFlags left out
                    let mut l2 = b;
                    let mut dr2 = Draws { v: &d, used: 0 };
                    let _ = goal::look_call(&mut l2, &k, 0, &LookOp::DirMap { dir: dirn as u32 }, &mut dr2);
                    neg += (l2.words() == after.words()) as usize;
                }
                _ => {}
            }
        }
        println!("{dir}: {n} SetHideLook pairs");
    }
    assert!(ran > 0 || std::env::var("SIM_ALLOW_SKIP").is_ok());
    println!("SetHideLook: {same}/{pairs} (LookAllowed {allowed}/{pairs}, an unpaired D {lone}) first {first:?} | negative control (no ModifyLookFlags): {neg}/{pairs}");
    assert!(pairs > 0, "no SetHideLook pair met");
    assert_eq!(same, pairs, "{first:?}");
    assert_eq!(allowed, pairs);
    assert_eq!(neg, 0, "the negative control agrees");
}
