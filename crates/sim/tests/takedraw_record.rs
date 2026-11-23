//! Lane aibody6: func_0057D710's GetScript draws (the AI body's weapon anim kind taken: each blend's representative's
//! script looked up again for the kind, else kind 0's -- a weighted one's PickVariant `rand()`), as the live loop draws
//! them: `sim::aitask::TakePlan` over the body as it stands, drawing from the game's stream AT the call, then the picks
//! made on the body from those draws (`sim::aipose::take_weapon_kind` over `Draws::any`). Held to the port's records
//! (ai17-*, cb-*, ai16-*; SOCOM_TAKE_RECS overrides): every AI SEAL frame whose `kb` weapon id differs from its `ka`
//! one (the kind taken in its Tick) -- the plan run on `ka`'s stack over the record's draws in that SEAL's
//! Tick (its `sC` .. `kb`: the band's func_005605A0 after ScanTick) must take exactly the PickVariant draws (`[rand]` at PickVariant's caller) the record shows there FIRST, in
//! order, and the picks they make must be `kb`'s representatives' scripts. Negative control (TAKE_NEG=1): each draw
//! taken one draw late (the window's next) -- the picks part.
mod common;

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    let all = ["ai17-shoot-1", "ai17-die-1", "ai16-shoot-1", "ai16-die-1", "cb-shoot-1", "cb-shoot-2", "cb-shoot-3", "cb-shoot-4", "cb-die-1"];
    std::env::var("SOCOM_TAKE_RECS")
        .map(|v| v.split(':').map(str::to_string).collect())
        .unwrap_or_else(|_| all.iter().map(|d| format!("{h}/.cache/socom-combat/{d}")).collect())
}

/// Each AI SEAL's Tick windows in order: (the PickVariant draws in it, every draw in it).
type Windows = std::collections::HashMap<u32, Vec<(Vec<i32>, Vec<i32>)>>;

/// The record's lines and windows. PickVariant's `[rand]` caller is the record's own: the address of the draw inside the
/// player's `[sim] Vb` .. `V` brackets (the port's PickVariant traced -- independent of the AI's windows), each build its
/// own (cb-shoot-4's build moved it); `callers.txt`'s or the older builds' 83c2c92 when no bracket draws.
fn windows(log: &str, dir: &str) -> (String, Windows, String) {
    let r = gamez::runlog::open(log).expect("the record");
    use std::io::BufRead;
    let mut out = String::new();
    let mut raw: std::collections::HashMap<u32, Vec<Vec<(String, i32)>>> = Default::default();
    let mut bracket: std::collections::HashMap<String, usize> = Default::default();
    let mut in_vb = false;
    // a SEAL's Tick: ScanTick's end (`sC`) to the phase line after Tick (`kb`) -- where the band's weapon kind is taken
    let mut open: Option<(u32, Vec<(String, i32)>)> = None;
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if let Some(v) = l.strip_prefix(b"[rand] ") {
            let v = String::from_utf8_lossy(v);
            let mut t = v.split_whitespace();
            if let (Some(a), Some(x)) = (t.next(), t.next().and_then(|x| x.parse::<i32>().ok())) {
                if in_vb {
                    *bracket.entry(a.to_string()).or_default() += 1;
                }
                if let Some((_, e)) = open.as_mut() {
                    e.push((a.to_string(), x));
                }
            }
            continue;
        }
        if l.starts_with(b"[sim] Vb") {
            in_vb = true;
        } else if l.starts_with(b"[sim] V ") {
            in_vb = false;
        }
        if !(l.starts_with(b"[ai] ") || l.starts_with(b"[sim] ")) {
            continue;
        }
        let l = String::from_utf8_lossy(&l);
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.len() >= 3 && t[0] == "[ai]" {
            if let Ok(id) = t[1].parse::<u32>() {
                if t[2] == "sC" {
                    open = Some((id, vec![]));
                } else if t[2] == "kb" {
                    let e = match open.take() {
                        Some((i, e)) if i == id => e,
                        o => {
                            open = o;
                            vec![]
                        }
                    };
                    raw.entry(id).or_default().push(e);
                }
            }
        }
        out.push_str(&l);
        out.push('\n');
    }
    let pick = bracket.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or_else(|| common::caller(dir, "_ZN12CAnimTypeRec11PickVariantEi", "83c2c92"));
    let w = raw
        .into_iter()
        .map(|(id, v)| (id, v.into_iter().map(|e| (e.iter().filter(|x| x.0 == pick).map(|x| x.1).collect(), e.iter().map(|x| x.1).collect())).collect()))
        .collect();
    (out, w, pick)
}

#[test]
fn takedraw_record() {
    let recs: Vec<String> = recs().into_iter().filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    common::require_records("takedraw_record", &recs.join(":"));
    if recs.is_empty() {
        return;
    }
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let neg = std::env::var("TAKE_NEG").as_deref() == Ok("1");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let cast = gamez::chars::Cast::open(&rdr);
    let rd = |a: u32| f32::from_le_bytes(ovl.ftscore.at(a, 4).expect("OVL1").try_into().unwrap());
    let (ease, water) = sim::machine::dynamics(&mut files).expect("dynamics.rdr");
    let dy = sim::step::dynamics(&mut files).expect("dynamics.rdr");
    let (mut takes, mut drawn, mut draws, mut first, mut same, mut refused, mut nodraw) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for dir in &recs {
        let (log, wins, pick) = windows(&format!("{dir}/run.log"), dir);
        let player: Option<u32> = log.lines().find_map(|l| l.strip_prefix("[sim] S ")).and_then(|r| r.split(' ').next()?.parse().ok());
        let mut ids: Vec<u32> = wins.keys().copied().filter(|i| Some(*i) != player).collect();
        ids.sort();
        let (mut t0, mut s0) = (takes, same);
        for id in ids {
            let rec = sim::record::seal_pose_record(&log, id);
            let posed: Vec<&sim::record::Frame> = rec.frames.iter().filter(|f| f.machine[1].is_some()).collect();
            let ws = &wins[&id];
            if posed.len() != ws.len() {
                println!("  {dir} SEAL {id}: {} kb frames vs {} kb windows -- skipped", posed.len(), ws.len());
                continue;
            }
            let changes: Vec<usize> = (0..posed.len())
                .filter(|&k| matches!((&posed[k].machine[0], &posed[k].machine[1]), (Some(a), Some(b)) if a.weapon_id != b.weapon_id))
                .collect();
            if changes.is_empty() {
                continue;
            }
            let pn = format!("[ai] {id} PN ");
            let Some(model) = log.lines().find_map(|l| l.strip_prefix(pn.as_str())).and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1)) else { continue };
            let ty = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(model.as_bytes())).expect("a type");
            let motion = common::motion_for(&mut files, &rec);
            let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
            let types = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the statics");
            let set = sets.find(&cast.chars.types[ty].anim_sets[0]).expect("the type's anim set");
            let arc = std::sync::Arc::new(sets.clone());
            let cx = sim::machine::Ctx {
                motion: &motion,
                sets: &sets,
                set: std::cell::Cell::new(set),
                moves: std::cell::Cell::new(sets.move_blends(set, &motion, types["CrouchStrafeLeft"])),
                types: types.clone(),
                slack: rd(0x3F3428),
                slack_t: rd(0x3F3420),
                ease,
                water,
                step_height: dy.step_height,
                picks: Default::default(),
                draws: Default::default(),
            };
            for k in changes {
                let (ka, kb) = (posed[k].machine[0].as_ref().unwrap(), posed[k].machine[1].as_ref().unwrap());
                let (picks, all) = &ws[k];
                takes += 1;
                let reps: Vec<i32> = ka.stack.blends.iter().rev().filter_map(|b| b.anims.first().map(|a| a.id as i32)).collect();
                let plan = sim::aitask::TakePlan::of(arc.clone(), set, reps);
                // the stream as the record shows it in the window (every caller's); the control a draw late
                let mut it = all.iter().copied().skip(neg as usize);
                let got = match (plan.0)(kb.weapon_id, &mut || it.next().unwrap_or(i32::MIN)) {
                    Ok(v) => v,
                    Err(e) => {
                        refused += 1;
                        println!("  {dir} SEAL {id} frame {}: the plan refused: {e}", posed[k].n);
                        continue;
                    }
                };
                if got.is_empty() {
                    nodraw += 1;
                } else {
                    drawn += 1;
                }
                draws += got.len();
                // the take's draws are the window's first PickVariant draws, in order
                let is_first = picks.len() >= got.len() && picks[..got.len()] == got[..] && all.first() == got.first().filter(|_| !neg);
                if is_first || (got.is_empty()) {
                    first += 1;
                } else {
                    println!("  {dir} SEAL {id} frame {}: the plan's draws {got:?}, the window's PickVariant draws {picks:?} (all {:?})", posed[k].n, &all[..all.len().min(6)]);
                }
                let mut b = ka.clone();
                *cx.draws.borrow_mut() = Some(sim::machine::Draws::any(&got));
                let r = sim::aipose::take_weapon_kind(&mut b, &cx, kb.weapon_id);
                let left = cx.draws.borrow_mut().take().map_or(0, |d| d.queue.len());
                if let Err(e) = r {
                    refused += 1;
                    println!("  {dir} SEAL {id} frame {}: the take refused: {e}", posed[k].n);
                    continue;
                }
                // the representatives' scripts against kb's (the blends both stacks hold, the anim step's pushes after)
                let n = b.stack.blends.len().min(kb.stack.blends.len());
                let ok = left == 0
                    && (0..n).all(|i| {
                        let (x, y) = (&b.stack.blends[i].anims[0], &kb.stack.blends[i].anims[0]);
                        x.id != y.id || x.script == y.script
                    });
                if ok {
                    same += 1;
                } else {
                    println!(
                        "  {dir} SEAL {id} frame {}: weapon {} -> {}: picks differ (draws {got:?}, left {left}): ours {:?} kb {:?}",
                        posed[k].n,
                        ka.weapon_id,
                        kb.weapon_id,
                        b.stack.blends.iter().map(|x| (x.anims[0].id, x.anims[0].script)).collect::<Vec<_>>(),
                        kb.stack.blends.iter().map(|x| (x.anims[0].id, x.anims[0].script)).collect::<Vec<_>>()
                    );
                }
            }
        }
        t0 = takes - t0;
        s0 = same - s0;
        println!("{dir} (PickVariant at {pick}): {t0} weapon kinds taken by AI SEALs, picks equal to kb {s0}");
    }
    println!(
        "takedraw_record{}: {takes} takes ({drawn} drawing, {nodraw} with no weighted lookup; {draws} draws), the draws the window's first PickVariant draws {first}/{takes}, kb's picks {same}/{takes}, refused {refused}",
        if neg { " (TAKE_NEG: a draw late)" } else { "" }
    );
    if neg {
        assert!(same < takes || drawn == 0, "the control parts nothing");
    } else {
        assert!(takes > 0, "no weapon kind taken in the records");
        assert_eq!(same, takes);
        assert_eq!(first, takes);
    }
}
