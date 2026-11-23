//! Lane combat3: the fall -- a killed SEAL's death anim pushed onto its body (`sim::machine::Body::die`,
//! func_005A2490: ClearToBase, the anim pushed dead, HangDeathCallback) and the dead body's ticks after it,
//! held to the port's records cb-shoot-3 and cb-shoot-1 (SOCOM_CB_REC overrides): every SEAL the record poses
//! (`[ai] <id> k<phase>`) that a `[cb] U .. alive 1 0` kills. The kill comes between two frames (the shot's
//! world tick); the stack the last phase line before it left, with `die` on the record's death anim (the pick
//! is death_record's), must be the next frame's `ka`; then each frame on from the last's end: the anim step
//! (`tick_anim`), Tick_0's (`tick0`) and the blend-in's run-down, against `kb` .. `ke`. A later hit on the
//! corpse (WeaponHitAnim's twitch: a new `die` within the death's 0.05..0.35) ends the run there.
//! Negative controls: no death pushed (the frame's stack as before), the anim pushed alive (state 1).
//! Lane combat4: the flinch -- each frame's non-fatal damaging hits on a posed SEAL (the player's included: its own
//! `[sim]` lines) as FindRandomDamageAnim's stance and pick and WeaponHitAnim's push, against the next frame's `ka`;
//! control: no flinch.
//! Lane combat5: cb-die-1 (the player's death: socom-port's test/sim_combat_die.pad with PLAT_CB_PLAYER_WEAK=1 -- NOT
//! the game: the player's armour zeroed and health halved at its first hit) -- the player's own death push (anim 7,
//! ClearToBase's picks after its last OnWeaponHit's entry), its 613 dead frames and their poses; a death the body
//! refuses (walker 6 dies changing weapons: func_005A5DA0's cut) and a flinch it refuses are counted as such. The
//! record was made by a later build: its `[rand]` callers are named in its `callers.txt` (common::caller).
mod common;

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_CB_REC")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/cb-shoot-3:{h}/.cache/socom-combat/cb-shoot-1:{h}/.cache/socom-combat/cb-die-1"))
        .split(':')
        .map(str::to_string)
        .collect()
}

/// The record's lines a pose record and the kills read, and the kills: (id, the `[sim] F` number after, the
/// PickVariant draws (`[rand] 83c2c92`: the port's caller there) between the death anim's pick and the kill --
/// ClearToBase's pops and the push looking their weighted scripts up).
type Kill = (u32, u32, Vec<i32>);
/// A non-fatal damaging hit (UpdateHealth's Damage anim: the health down, a bullet's type 5): (id, the `[sim] F` number
/// after, where, the `[rand]` draws since its OnWeaponHit's entry -- FindRandomDamageAnim's, then the push's picks).
type Hit = (u32, u32, usize, Vec<i32>);
static HITS: std::sync::Mutex<Vec<Hit>> = std::sync::Mutex::new(vec![]);
fn lines_of(log: &str) -> (String, Vec<Kill>) {
    let r = gamez::runlog::open(log).expect("the record");
    use std::io::BufRead;
    let mut out = String::new();
    let mut kills = vec![];
    let mut pending: Vec<(u32, Vec<i32>)> = vec![];
    let mut picks: Vec<i32> = vec![];
    let mut since_h: Vec<i32> = vec![];
    let mut hits: Vec<(u32, usize, Vec<i32>)> = vec![];
    HITS.lock().unwrap().clear();
    // the port's callers (a record made by another build names its own: `callers.txt` beside it)
    let dir = log.rsplit_once('/').map_or(".", |d| d.0);
    let pick = common::caller(dir, "_ZN12CAnimTypeRec11PickVariantEi", "83c2c92");
    let death_pick = format!("[rand] {} ", common::caller(dir, "func_005A0950", "8440171"));
    let pick_pfx = format!("[rand] {pick} ");
    // (lane pplayer17) FindRandomDamageAnim's own rand() % n where its list has more than one (cb-die-1's teammate 4 hit
    // standing mid-stance-change: where 2 stand is [160, 163]) -- named only by a record's callers.txt ("-": none)
    let damage_pick = common::caller(dir, "_ZN10CZSealBody20FindRandomDamageAnimE15DAMAGE_LOCATIONPb", "-");
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if l.starts_with(b"[cb] H ") {
            since_h.clear();
            // (lane combat5) a kill's ClearToBase picks come after its OnWeaponHit's entry: a single-entry death list
            // draws no pick to clear them (the player's death, cb-die-1)
            picks.clear();
        } else if let Some(v) = l.strip_prefix(b"[rand] ") {
            // (PickVariant's, the port's 83c2c92, alone: the first hit of a round on the player draws one at
            // 8485d4e before UpdateHealth -- not the flinch's, whose lists here are all single)
            let v = String::from_utf8_lossy(v);
            let mut w = v.split_whitespace();
            if let (Some(a), Some(x)) = (w.next().filter(|a| *a == pick || *a == damage_pick), w.next().and_then(|x| x.parse().ok())) {
                let _ = a;
                since_h.push(x);
            }
        }
        if l.starts_with(death_pick.as_bytes()) {
            picks.clear();
        } else if let Some(v) = l.strip_prefix(pick_pfx.as_bytes()) {
            picks.push(String::from_utf8_lossy(v).trim().parse().unwrap());
        }
        if !(l.starts_with(b"[ai] ") || l.starts_with(b"[sim] ") || l.starts_with(b"[cb] ")) {
            continue;
        }
        let l = String::from_utf8_lossy(&l);
        let t: Vec<&str> = l.split_whitespace().collect();
        if l.starts_with("[cb] U ") && t[t.len() - 2] == "1" && t[t.len() - 1] == "0" {
            pending.push((t[2].parse().unwrap(), std::mem::take(&mut picks)));
        } else if l.starts_with("[cb] U ") && t[t.len() - 1] == "1" && t[4] == "5" && t[6] != t[7] {
            hits.push((t[2].parse().unwrap(), t[3].parse().unwrap(), since_h.clone()));
        } else if l.starts_with("[sim] F ") {
            let n: u32 = t[2].parse().unwrap();
            kills.extend(pending.drain(..).map(|(id, p)| (id, n, p)));
            HITS.lock().unwrap().extend(hits.drain(..).map(|(id, w, d)| (id, n, w, d)));
        }
        if l.starts_with("[ai] ") || l.starts_with("[sim] ") {
            out.push_str(&l);
            out.push('\n');
        }
    }
    (out, kills)
}

#[test]
fn fall_record() {
    let recs: Vec<String> = recs().into_iter().filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).collect();
    common::require_records("fall_record", &recs.join(":"));
    if recs.is_empty() {
        return;
    }
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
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
    let (mut twitches, mut kinds) = (0, 0);
    let (mut posed_n, mut posed_same, mut pose_ok, mut pose_neg) = (0, 0, true, 0);
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
    let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, &mut vu0).expect("the look tables");
    let mut death_refused = 0;
    let mut fl_quiet = 0;
    let (mut deaths, mut pushed, mut frames, mut held, mut neg) = (0, 0, 0, 0, [0usize; 2]);
    let damanim = gamez::chars::read_rdr(&mut files, b"damanim.rdr").expect("damanim.rdr");
    let (mut fl_n, mut fl_same, mut fl_refused, mut fl_neg) = (0, 0, 0, 0);
    for dir in &recs {
        let (log, kills) = lines_of(&format!("{dir}/run.log"));
        let hits = HITS.lock().unwrap().clone();
        let player: Option<u32> = log.lines().find_map(|l| l.strip_prefix("[sim] S ")).and_then(|r| r.split(' ').next()?.parse().ok());
        // the flinches: each frame's damaging hits on a posed SEAL, from the stack before them to the next frame's ka
        let mut by: std::collections::BTreeMap<(u32, u32), Vec<(usize, Vec<i32>)>> = Default::default();
        for (id, n, w, d) in hits {
            by.entry((id, n)).or_default().push((w, d));
        }
        let mut recs_by: std::collections::HashMap<u32, sim::record::Record> = Default::default();
        for ((id, fno), hs) in &by {
            // (a frame that also kills the SEAL: the death's ClearToBase takes the flinch off -- not a flinch's hold)
            if kills.iter().any(|k| k.0 == *id && k.1 == *fno) {
                continue;
            }
            // the player (the run's first `[sim] S`) is the record's own `[sim]` lines; any other SEAL its `[ai] <id>`
            let me = player == Some(*id);
            let rec = recs_by.entry(*id).or_insert_with(|| if me { sim::record::parse(&log) } else { sim::record::seal_pose_record(&log, *id) });
            let Some(k) = rec.frames.iter().position(|f| f.n == *fno as usize && f.machine[0].is_some()) else {
                println!("  flinch SEAL {id} frame {fno}: not posed by this record");
                continue;
            };
            let pn = if me { "[sim] PN ".to_string() } else { format!("[ai] {id} PN ") };
            let Some(model) = log.lines().find_map(|l| l.strip_prefix(pn.as_str())).and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1)) else { continue };
            let ty = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(model.as_bytes())).expect("a type");
            let motion = common::motion_for(&mut files, rec);
            let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
            let types = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the statics");
            let set = sets.find(&cast.chars.types[ty].anim_sets[0]).expect("the type's anim set");
            let da = sim::damage::DeathAnims::read(&damanim, &|n| sets.type_named(n).unwrap_or(-1));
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
            let Some(before) = rec.frames[..k].iter().rev().find_map(|f| f.machine.iter().rev().flatten().next()).cloned() else { continue };
            let ka = rec.frames[k].machine[0].clone().unwrap();
            fl_n += 1;
            let run = |ctl: bool| -> Result<sim::machine::Body, String> {
                let mut b = before.clone();
                for (w, d) in hs {
                    let mut q: std::collections::VecDeque<i32> = d.iter().copied().collect();
                    let st = b.damage_stance(&cx)?;
                    let anim = da.pick_damage(*w, st, &mut || q.pop_front().unwrap_or(i32::MIN));
                    *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &q.iter().copied().collect::<Vec<_>>()));
                    let pushed = if anim != -1 && !ctl { b.flinch(&cx, anim)? } else { false };
                    let left = cx.draws.borrow_mut().take().map_or(0, |d| d.queue.len());
                    if !ctl && left > 0 {
                        return Err(format!("{left} of the record's draws not taken"));
                    }
                    if !ctl {
                        println!("  flinch SEAL {id} frame {fno}: where {w} stance {st} anim {anim} pushed {pushed}; draws {d:?}, {left} left");
                    }
                }
                Ok(b)
            };
            let cmp = |b: &sim::machine::Body| {
                let mut o = b.clone();
                o.m_2e0 = ka.m_2e0;
                o.diff(&ka)
            };
            match run(false) {
                Ok(b) => match cmp(&b) {
                    None => fl_same += 1,
                    Some(d) => println!("  flinch SEAL {id} frame {fno} ({} hits, draws {:?}): {d}", hs.len(), hs.iter().map(|h| &h.1).collect::<Vec<_>>()),
                },
                Err(e) => {
                    fl_refused += 1;
                    println!("  flinch SEAL {id} frame {fno}: refused {e}");
                }
            }
            let broke = run(true).map_or(true, |b| cmp(&b).is_some());
            fl_neg += broke as usize;
            // (lane combat5) a frame whose hits pushed no flinch (cb-die-1's teammate 4 and walker 6: anim 158 not
            // pushed over their own blends) is the control's own answer: not a break to ask for
            if !broke {
                fl_quiet += 1;
                println!("  flinch SEAL {id} frame {fno}: no flinch pushed (the control agrees)");
            }
        }
        println!("{dir}: kills {kills:?}");
        for (id, fno, picks) in &kills {
            let (id, fno) = (*id, *fno);
            // (lane combat5) the player's death: its own `[sim]` lines
            let me = player == Some(id);
            let rec = if me { sim::record::parse(&log) } else { sim::record::seal_pose_record(&log, id) };
            let Some(k) = rec.frames.iter().position(|f| f.n == fno as usize && f.machine[0].is_some()) else {
                println!("  SEAL {id}: not posed by this record");
                continue;
            };
            let pn = if me { "[sim] PN ".to_string() } else { format!("[ai] {id} PN ") };
            let model = log
                .lines()
                .find_map(|l| l.strip_prefix(pn.as_str()))
                .and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1))
                .expect("the SEAL's model")
                .to_string();
            let ty = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(model.as_bytes())).expect("a type");
            let motion = common::motion_for(&mut files, &rec);
            let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
            let types = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the statics");
            let set = sets.find(&cast.chars.types[ty].anim_sets[0]).expect("the type's anim set");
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
            deaths += 1;
            let before = rec.frames[..k].iter().rev().find_map(|f| f.machine.iter().rev().flatten().next()).expect("a stack before").clone();
            let ka = rec.frames[k].machine[0].clone().unwrap();
            let mut death = ka.stack.top().expect("a top").anim_type as i32;
            let prev_n = rec.frames[..k].iter().rev().find(|f| f.machine.iter().any(|m| m.is_some())).map(|f| f.n);
            let sc = |b: &sim::machine::Body| b.stack.blends.iter().map(|x| (x.anim_type, x.rep().script.map(|s| (s.arch, s.rdr)))).collect::<Vec<_>>();
            println!("  SEAL {id}: before (frame {prev_n:?}) weapon {} {:?}; ka weapon {} {:?}", before.weapon_id, sc(&before), ka.weapon_id, sc(&ka));
            let dt = |f: &sim::record::Frame| f.phases[0].as_ref().and_then(|a| a.mv.as_ref()).map_or(f.dt, |m| m.m_2e0);
            // the push (and the two controls)
            let try_push = |ctl: u8| -> Option<sim::machine::Body> {
                let mut b = before.clone();
                let w = b.weapon_id;
                *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(w, picks));
                b.m_2e0 = dt(&rec.frames[k]);
                match ctl {
                    0 => b.die(&cx, death).ok()?,
                    1 => {}
                    _ => {
                        b.clear_to_base(&cx, false).ok()?;
                        b.push(&cx, death, 1, false).ok()?;
                    }
                }
                let left = cx.draws.borrow_mut().take().map_or(0, |d| d.queue.len());
                if ctl == 0 && left > 0 {
                    println!("  SEAL {id}: {left} of the record's draws not taken");
                    return None;
                }
                Some(b)
            };
            let cmp = |b: &sim::machine::Body, r: &sim::machine::Body| {
                let mut ours = b.clone();
                // (the tick's inputs: PreTick's, the controller's -- the record's)
                ours.m_2e0 = r.m_2e0;
                ours.diff(r)
            };
            let mut b = match try_push(0) {
                Some(b) => b,
                None => {
                    let e = { let mut b = before.clone(); b.die(&cx, death).err() };
                    println!("  SEAL {id}: the push refused: {e:?}");
                    // (lane combat5) a refusal the body names (cb-die-1's walker 6 dies changing weapons) is counted
                    // as such; any other failed push fails the test
                    if e.is_some_and(|e| e.contains("not written")) {
                        death_refused += 1;
                    }
                    continue;
                }
            };
            match cmp(&b, &ka) {
                None => pushed += 1,
                Some(d) => println!("  SEAL {id} frame {fno} ka: {d}"),
            }
            for c in [1u8, 2] {
                neg[c as usize - 1] += try_push(c).is_none_or(|x| cmp(&x, &ka).is_some()) as usize;
            }
            b = ka.clone();
            // the dead body's frames: the stack from the record's ka (PreTick's) each frame
            let mut run = 0;
            'frames: for f in &rec.frames[k..] {
                let Some(ka) = &f.machine[0] else { break };
                let top = ka.stack.top().map(|t| t.anim_type as i32);
                if top != Some(death) {
                    // WeaponHitAnim's twitch: a hit on the corpse within its death's 0.05..0.35 pushes a death again
                    // (the anim the record's: its pick is FindRandomDeathAnim's / func_005A0950's)
                    let Some(t) = top else { break };
                    let mut tw = b.clone();
                    *cx.draws.borrow_mut() = None;
                    match tw.die(&cx, t).map(|_| cmp(&tw, ka)) {
                        Ok(None) => {
                            twitches += 1;
                            death = t;
                        }
                        r => {
                            println!("  SEAL {id} frame {}: the twitch to anim {t}: {r:?}", f.n);
                            break;
                        }
                    }
                }
                b = ka.clone();
                // the AI's weapon anim kind (its Tick's: the awareness band's func_005604D0 -- the AI's input, the
                // record's kb), taken as aipose's next_frame does
                if let Some(w) = f.machine[1].as_ref().map(|k| k.weapon_id).filter(|&w| w != b.weapon_id) {
                    sim::aipose::take_weapon_kind(&mut b, &cx, w).unwrap();
                    kinds += 1;
                }
                if let Err(e) = sim::aipose::dead_step(&mut b, &cx, dt(f)) {
                    println!("  SEAL {id} frame {}: refused {e}", f.n);
                    break;
                }
                if let (Some(c), Some(d)) = (&f.machine[2], &f.machine[3])
                    && c.desired_state != d.desired_state
                {
                    println!(
                        "  SEAL {id} frame {}: REFUSED -- PostTick's stance asked on the dead body (desired {} -> {}: the body off its ground, velW.y; not written)",
                        f.n, c.desired_state, d.desired_state
                    );
                    break;
                }
                frames += 1;
                for p in 1..5 {
                    let Some(r) = &f.machine[p] else { continue };
                    if let Some(d) = cmp(&b, r) {
                        println!("  SEAL {id} frame {} k{}: {d}", f.n, ['a', 'b', 'c', 'd', 'e'][p]);
                        break 'frames;
                    }
                }
                held += 1;
                run += 1;
            }
            println!("  SEAL {id} (anim {death}): {run} dead frames held");
            // the pose of those frames (sim::aipose free from the last living frame's): every stage's parts
            let mut part = rec.clone();
            part.frames = rec.frames[k - 1..k + run].to_vec();
            let inp = sim::aipose::Inputs { motion: &motion, tables: &tables, prone: sim::aipose::prone_script(&sets, &motion) };
            // the control: the death's blend taken off every stack (the body posed as if it never fell)
            let mut alive = part.clone();
            for f in alive.frames.iter_mut().skip(1) {
                for m in f.machine.iter_mut().flatten() {
                    if m.stack.blends.len() > 1 && m.stack.top().is_some_and(|t| t.state == 8) {
                        m.stack.blends.pop();
                    }
                }
            }
            for (c, name) in [(0u8, "posed"), (1, "control: no death blend")] {
                let r = sim::aipose::run(if c == 0 { &part } else { &alive }, &inp, &mut vu0, sim::aipose::Mode::Free);
                println!("  SEAL {id} {name}: stages q r b d {:?} of {:?}; refused {:?}; first {:?}", r.same, r.n, r.refused, r.first.iter().flatten().next());
                if c == 1 {
                    pose_neg += (r.same[3] < r.n[3] || !r.refused.is_empty()) as usize;
                } else {
                    posed_n += r.n[3];
                    posed_same += r.same[3];
                    pose_ok &= r.same == r.n && r.refused.is_empty() && r.n[3] > 0;
                }
            }
        }
    }
    // (lane combat4: every damaging hit on walkers 6/7 lands in its killing frame, but the player's are not -- walker 6's
    // pistol hits the player crouched, 3 frames in cb-shoot-3 and 5 in cb-shoot-1, its own `[sim] k*` lines the stacks)
    println!("flinches: {fl_same} of {fl_n} frames' stacks after the hits bit for bit; {fl_refused} refused; control (no flinch) {fl_neg}");
    assert!(fl_n > 0, "a non-fatal hit on a posed SEAL");
    // (lane combat5: cb-die-1's teammate 4 hit while its stance changes -- FindRandomDamageAnim there refused; lane
    // pplayer17: written, its blend 17 forward at 0.19 -> stand, the draw 1150912749 % 2 -> 163, the port's)
    assert_eq!(fl_same + fl_refused, fl_n, "the flinches");
    assert!(fl_same > fl_refused, "most flinches held");
    assert_eq!(fl_neg + fl_quiet, fl_n, "the control (no flinch) must break every flinch frame that pushed one");
    assert!(fl_quiet < fl_n);
    println!("{deaths} deaths, {pushed} pushes bit for bit, {twitches} twitches, {kinds} weapon kinds taken (the AI's), {held} of {frames} dead frames; controls {neg:?}");
    assert!(deaths > 0);
    println!("{death_refused} deaths refused (a body's own refusal)");
    assert_eq!(pushed + death_refused, deaths);
    assert_eq!(held, frames);
    println!("the dead frames posed: {posed_same} of {posed_n} d stages");
    assert!(pose_ok, "the dead body's pose");
    assert_eq!(pose_neg, pushed, "the pose control must break every death");
    assert_eq!(neg, [pushed, pushed], "each control must break every push");
}
