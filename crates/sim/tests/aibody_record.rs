//! Lane aibody: an AI SEAL's body driven through `sim::play::Player` (the viewer's one body driver for every AI SEAL:
//! CZSealBody's PreTick/Tick, ComputeNextPosition, PostPreTick, OrientParts -- one class for the player and an AI)
//! held to the port's AI body lines (`[ai] <id> a..e`, `k*`, `P*`: socom-port `PLAT_POSE_TRACE=2`), the controller's
//! output fed from the record: the `a` line's throttles (CSealCtrlAi::Tick's, lane ai15's to compute) and stance
//! asked, its m_doPostTick. The body is seeded from the record's frame (`Player::seed`, as play_record's
//! `SOCOM_PLAY_FROM=record`) and run free from there: its place, turn and state are its own each frame after.
//! The fudge velocities (m_fudge_velM/W: PathFollowTick's push) are fed zero: a frame they are not is where a
//! SEAL stops being held (said).
//!
//! SOCOM_AB_RECS (default ~/.cache/socom-sense/sn3-meet6A and ~/.cache/socom-combat/cb-shoot-{1..4}),
//! SOCOM_AB_IDS (default the terrorists 6, 7, 8, 9, 22, 23, 24 and the teammates 3, 4, 5), SOCOM_AB_FRAMES (frames
//! run per SEAL, default 600), AB_TF (each frame's top blend, ours and the port's, and the draws fed). Negative control: the throttles zeroed (a walker's or turner's place must part).
mod common;
use sim::play::{Input, Player, Setup};
use sim::record;

fn bits<const N: usize>(a: &[f32; N]) -> [u32; N] {
    a.map(f32::to_bits)
}

#[derive(Default, Debug)]
struct Run {
    frames: usize,
    moved: usize,
    turned: usize,
    first_diff: Option<(usize, String)>,
    refused: Option<(usize, String)>,
    end: Option<(usize, &'static str)>,
    stage: Option<(usize, String)>,
    /// Frames the controller's look write was fed (an `l` line of the SEAL's since the last frame, the pose line's
    /// look not ours), and frames LookTick turned a look not done.
    looks_fed: usize,
    /// (lane ai28) CLook::SetDir from ours (the last frame's, after its LookTick) to the record's goal and rate: (agree,
    /// tried, first parting)
    setdir: (usize, usize, Option<String>),
    looks_ticked: usize,
    /// Frames the controller placed the body in its PreTick (the `a` line's place, turn or altitude not the last
    /// `e` line's: CSealCtrlAi's, outside the body) -- fed from the `a` line.
    placed: usize,
    /// UpdateViewCone from this body (lane aibody2): the head (GetHeadPosW of the parts this tick posed), the look
    /// (m_look's curr_dir through the node) and the node's back against the next frame's `T` line's cone (its range and
    /// field of view the line's): (compared, equal, the direction one ulp off), the first difference.
    cones: (usize, usize, usize),
    cone_diff: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn run(rec: &record::Record, draws: &std::collections::HashMap<usize, [Vec<i32>; 2]>, lframes: &std::collections::HashSet<usize>, cones: &std::collections::HashMap<usize, sim::sense::Cone>, at: usize, st: &sim::play::Statics, col: &mut sim::collide::Collide, vu0: &mut sim::body::Vu0, gear: [Option<([f32; 3], [f32; 4])>; 3], limit: usize, zero_thr: bool) -> Run {
    let mut r = Run::default();
    let Some(mut p) = Player::seed_ai(rec, at, st, gear) else {
        r.refused = Some((rec.frames[at].n, "the seed frame lacks a group".into()));
        return r;
    };
    let e0 = rec.frames[at].phases[4].clone().unwrap();
    for f in rec.frames[at + 1..].iter().take(limit) {
        // a frame no SEAL ticks in (the world paused: the player's lines are missing too) is skipped
        let (Some(a), Some(e)) = (f.phases[0].as_ref(), f.phases[4].as_ref()) else {
            if f.phases.iter().all(|p| p.is_none()) {
                continue;
            }
            r.end = Some((f.n, "the record's frame has no a/e line"));
            break;
        };
        // the controller's placing (its PreTick, before the a line): the place, the turn and the altitude fed
        if bits(&a.pos) != bits(&p.pos) || bits(&a.quat) != bits(&p.quat.0) || bits(&a.alt_pos) != bits(&p.alt.pos) || bits(&a.alt_norm) != bits(&p.alt.norm) {
            if a.alt_poly && (bits(&a.alt_pos) != bits(&p.alt.pos) || bits(&a.alt_norm) != bits(&p.alt.norm)) {
                r.end = Some((f.n, "the controller placed the body on a polygon (its flags unprinted)"));
                break;
            }
            p.pos = a.pos;
            p.quat = sim::body::Quat(a.quat);
            if !a.alt_poly {
                // no polygon printed: an altitude with neither node nor polygon (TeleportTo's, lane pplayer7: the
                // material 0's foot offset) -- every SEAL's at sn3-meet6A 146 / cb-shoot 122, the normal up
                p.alt = sim::play::Ground { pos: a.alt_pos, norm: a.alt_norm, flags: 0, region: u32::MAX };
            }
            r.placed += 1;
        }
        let Some(thr) = a.thr else {
            r.end = Some((f.n, "the a line prints no throttles"));
            break;
        };
        let mut inp = Input::live([0x80; 4], vec![0; 16], 0.0, f.dt);
        inp.options = None;
        inp.ticks = a.do_post_tick == Some(true);
        let d = draws.get(&f.n).cloned().unwrap_or_default();
        if std::env::var("AB_TF").is_ok() && !(d[0].is_empty() && d[1].is_empty()) {
            eprintln!("draws {} {:?}", f.n, d);
        }
        inp.draws = Some([sim::machine::Draws::any(&d[0]), sim::machine::Draws::any(&d[1])]);
        inp.fire = Some(sim::play::FireFeed { target_sum: Some(0), ..Default::default() });
        let thr = if zero_thr { [0.0; 4] } else { thr };
        inp.ai = Some((thr, a.stance.as_ref().map(|s| s.desired_state), [0.0; 3], [0.0; 3]));
        // (lane aibody2) the look: the controller's writes (CLook::SetDir: ScanTick's, lane ai15's) fed from the
        // pose line before Tick_0 where the SEAL printed a look call (`l`) since the last frame and its look is not
        // ours; LookTick and ApplyLookAnim are the body's
        if let Some(q) = f.pose('q')
            && let Some((quat0, cross)) = q.look_q
        {
            let l = &q.looks[0];
            let theirs = sim::pose::LookState { curr_dir: l.curr_dir, quat0, cross, delta_t: l.delta_t, frac_t: l.frac_t, done: l.done, goal_dir: l.goal_dir, rate: l.rate };
            if p.ai_look != Some(theirs) {
                if lframes.contains(&f.n) || lframes.contains(&(f.n - 1)) {
                    // (lane ai28) the controller's SetDir held: ours set to the record's goal at its rate
                    if let Some(mut mine) = p.ai_look
                        && theirs.goal_dir != mine.goal_dir
                    {
                        mine.set_dir(theirs.goal_dir, theirs.rate);
                        r.setdir.1 += 1;
                        let b = |l: &sim::pose::LookState| (l.curr_dir.map(f32::to_bits), l.quat0.map(f32::to_bits), l.cross.map(f32::to_bits), l.delta_t.to_bits(), l.frac_t.to_bits(), l.done);
                        if b(&mine) == b(&theirs) {
                            r.setdir.0 += 1;
                        } else if r.setdir.2.is_none() {
                            r.setdir.2 = Some(format!("frame {}: ours {mine:?} theirs {theirs:?}", f.n));
                        }
                    }
                    inp.ai_look = Some(theirs);
                    r.looks_fed += 1;
                } else if r.stage.is_none() {
                    r.stage = Some((f.n, format!("the look before Tick_0 {:?} the port's {:?}", p.ai_look, theirs)));
                }
            }
            if !theirs.done {
                r.looks_ticked += 1;
            }
            // PitchAnim's aim (IsAi: GetAP, else GetFP; m_1464; the aim goal) -- the controller's
            if let Some(x) = &q.ax {
                inp.ai_pitch = Some(sim::pose::AiPitch { is_ai: x.is_ai, aim_valid: x.aim_valid, ap: x.ap.or(x.fp), m_1464: x.m_1464, goal: q.aim_goal, quat: a.quat });
            }
        }
        // the AI's LOD flags (UpdateLODFlags', the record's pose line)
        if let Some(q) = f.pose('q') {
            p.set_lod(q.interpolate, q.lean, q.recoil_on);
        }
        let o = match p.tick(st, col, vu0, &inp) {
            Ok(o) => o,
            Err(why) => {
                r.refused = Some((f.n, why.to_string()));
                break;
            }
        };
        r.frames += 1;
        if let (Some(t), Some(l)) = (cones.get(&(f.n + 1)), p.ai_look) {
            let mm = sim::throw::node_matrix(&p.quat.0, p.pos);
            if let Ok(h) = sim::dipool::part_w(&p.ps.parts, vu0, &mm, "head") {
                let ours = sim::sense::view_cone_ai(h, sim::throw::rotate(&mm, l.curr_dir), &mm, t.height, t.radius / t.height);
                let ulp = (0..3).map(|i| (ours.dir[i].to_bits() as i64 - t.dir[i].to_bits() as i64).abs()).max().unwrap();
                r.cones.0 += 1;
                if bits(&ours.pos) == bits(&t.pos) && ulp == 0 {
                    r.cones.1 += 1;
                } else if bits(&ours.pos) == bits(&t.pos) && ulp == 1 {
                    r.cones.2 += 1;
                } else if r.cone_diff.is_none() {
                    r.cone_diff = Some(format!("frame {}: pos {:?} dir {:?}, the port's {:?} {:?}", f.n + 1, ours.pos, ours.dir, t.pos, t.dir));
                }
            }
        }
        if bits(&e.pos) != bits(&e0.pos) {
            r.moved += 1;
        }
        if bits(&e.quat) != bits(&e0.quat) {
            r.turned += 1;
        }
        // the stages before the end, each said at the first frame it parts (a: PreTick's cut throttles, b: Tick's
        // velM, ComputeNextPosition's next quat/velW/f44, d: PrePostTick's turn)
        let mut stage = vec![];
        if let Some(s) = &o.a
            && bits(&s.sthr) != bits(&a.sthr)
        {
            stage.push(format!("a.sthr {:?} the port's {:?}", s.sthr, a.sthr));
        }
        if let (Some(s), Some(b)) = (&o.b, &f.phases[1]) {
            if bits(&s.vel_m) != bits(&b.vel_m) {
                stage.push(format!("b.velM {:?} the port's {:?}", s.vel_m, b.vel_m));
            }
            if let Some(mv) = &b.mv
                && (bits(&o.next_quat) != bits(&mv.next_quat) || bits(&o.next_velw) != bits(&mv.next_velw) || bits(&o.f44) != bits(&mv.f44))
            {
                stage.push(format!("b.next quat/velW/f44 {:?} {:?} {:?} the port's {:?} {:?} {:?}", o.next_quat, o.next_velw, o.f44, mv.next_quat, mv.next_velw, mv.f44));
            }
        }
        if let (Some(sd), Some(d)) = (&o.d, &f.phases[3])
            && bits(&sd.quat) != bits(&d.quat)
        {
            stage.push(format!("d.quat {:?} the port's {:?}", sd.quat, d.quat));
        }
        if o.e.st != e.st || f.machine[4].as_ref().is_some_and(|m| m.stack.state != p.body.stack.state) {
            stage.push(format!("state {} the port's {}", p.body.stack.state, e.st));
        }
        if bits(&p.alt.norm) != bits(&e.alt_norm) || bits(&p.alt.pos) != bits(&e.alt_pos) {
            stage.push(format!("e.alt {:?} {:?} the port's {:?} {:?}", p.alt.pos, p.alt.norm, e.alt_pos, e.alt_norm));
        }
        if let Some(m) = &f.machine[4]
            && let (Some(ob), Some(rb)) = (p.body.stack.blends.last(), m.stack.blends.last())
            && (ob.tfrac.to_bits() != rb.tfrac.to_bits() || ob.anim_type != rb.anim_type)
        {
            stage.push(format!("e.top {} tfrac {} the port's {} {}", ob.anim_type, ob.tfrac, rb.anim_type, rb.tfrac));
        }
        if std::env::var("AB_TF").is_ok() && let (Some(m), Some(ob)) = (&f.machine[4], p.body.stack.blends.last()) && let Some(rb) = m.stack.blends.last() {
            eprintln!("tf {} dt {} ours {} {} port {} {} n {} ours {:?} port {:?}", f.n, f.dt, ob.anim_type, ob.tfrac, rb.anim_type, rb.tfrac, m.stack.blends.len(), ob.anims.iter().map(|a| (a.script, a.playback, a.wt, a.script_wt)).collect::<Vec<_>>(), rb.anims.iter().map(|a| (a.script, a.playback, a.wt, a.script_wt)).collect::<Vec<_>>());
        }
        if !stage.is_empty() && r.stage.is_none() && std::env::var("AB_DUMP").is_ok() {
            if let Some(m) = &f.machine[1] {
                eprintln!("ours kb-ish: {:?}\n the port's kb: {:?}", p.body.stack.blends.last(), m.stack.blends.last());
                eprintln!("ours fields: velm {:?} 23c {} 240 {} 244 {} ; port {:?} {} {} {}", p.body.vel_m, p.body.m_23c, p.body.m_240, p.body.m_244, m.vel_m, m.m_23c, m.m_240, m.m_244);
            }
        }
        if !stage.is_empty() && r.stage.is_none() {
            r.stage = Some((f.n, stage.join("; ")));
        }
        let same = bits(&o.e.pos) == bits(&e.pos) && bits(&o.e.quat) == bits(&e.quat) && o.e.st == e.st;
        if !same && r.first_diff.is_none() {
            r.first_diff = Some((f.n, format!("pos {:?} quat {:?} st {} the port's {:?} {:?} {}", o.e.pos, o.e.quat, o.e.st, e.pos, e.quat, e.st)));
            break;
        }
    }
    r
}

/// The frames SEAL `id` printed a look call in (`[ai] <id> l ...`: goal.rs's SetDefaultLookParams/LookAt lines).
fn look_frames(log: &str, id: u32) -> std::collections::HashSet<usize> {
    let me = format!("[ai] {id} l ");
    let mut frame = 0usize;
    let mut out = std::collections::HashSet::new();
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
        } else if l.starts_with(&me) {
            out.insert(frame);
        }
    }
    out
}

/// The `[rand]` return address inside the player's PickVariant brackets (`[sim] Vb` .. `[sim] V`).
fn pick_ra(log: &str) -> Option<String> {
    let mut open = false;
    for l in log.lines() {
        if l.starts_with("[sim] Vb") {
            open = true;
        } else if l.starts_with("[sim] V ") {
            open = false;
        } else if open && let Some(r) = l.strip_prefix("[rand] ") {
            return r.split(' ').next().map(str::to_string);
        }
    }
    None
}

/// SEAL `id`'s PickVariant draws by frame, PreTick's and Tick's: the scheduler runs each phase SEAL by SEAL and a
/// SEAL's phase line is printed at the phase's end, so the draws at PickVariant's call since the last phase line of
/// any SEAL, up to `[ai] id a` (b), are its PreTick's (Tick's).
fn pick_draws(log: &str, id: u32, ra: Option<String>) -> std::collections::HashMap<usize, [Vec<i32>; 2]> {
    let mut m: std::collections::HashMap<usize, [Vec<i32>; 2]> = Default::default();
    let Some(ra) = ra else { return m };
    let (mut frame, mut pending) = (0usize, vec![]);
    let me = format!("[ai] {id} ");
    let phase = |rest: &str| -> Option<char> {
        let b = rest.as_bytes();
        (matches!(b.first(), Some(b'a'..=b'e')) && b.get(1) == Some(&b' ')).then(|| b[0] as char)
    };
    for l in log.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            pending.clear();
        } else if let Some(r) = l.strip_prefix("[rand] ") {
            let mut t = r.split(' ');
            if t.next() == Some(ra.as_str())
                && let Some(v) = t.next().and_then(|x| x.parse().ok())
            {
                pending.push(v);
            }
        } else if let Some(r) = l.strip_prefix("[sim] ").filter(|r| phase(r).is_some()) {
            let _ = r;
            pending.clear();
        } else if let Some(r) = l.strip_prefix("[ai] ") {
            let rest = r.split_once(' ').map_or("", |x| x.1);
            if let Some(c) = phase(rest) {
                if l.starts_with(&me) && (c == 'a' || c == 'b') {
                    m.entry(frame).or_default()[(c == 'b') as usize] = std::mem::take(&mut pending);
                }
                pending.clear();
            }
        }
    }
    m
}

#[test]
fn aibody_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_AB_RECS").unwrap_or_else(|_| {
        let mut v = vec![format!("{home}/.cache/socom-sense/sn3-meet6A")];
        v.extend((1..=4).map(|k| format!("{home}/.cache/socom-combat/cb-shoot-{k}")));
        v.join(":")
    });
    let ids: Vec<u32> = std::env::var("SOCOM_AB_IDS").unwrap_or_else(|_| "6,7,8,9,22,23,24,3,4,5".into()).split(',').filter_map(|x| x.parse().ok()).collect();
    let limit: usize = std::env::var("SOCOM_AB_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
    common::require_records("aibody_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap());
    let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
    let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
    let cast = gamez::chars::Cast::open(&crdr);
    let gear = sim::pose::gear_of(&gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default()));
    let (mut held, mut tried, mut ctl_parted, mut ctl_moving) = (0usize, 0usize, 0usize, 0usize);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log).into_owned();
        let kits = record::kit_starts(&log);
        // PickVariant's rand call: the return address the player's `Vb`..`V` brackets hold (one in each record)
        let pv = pick_ra(&log);
        let senses = sim::sense::senses(&log);
        for &id in &ids {
            let pn = format!("[ai] {id} PN ");
            let Some(mname) = log.lines().find_map(|l| l.strip_prefix(pn.as_str())).and_then(|r| r.split(' ').skip_while(|w| *w != "model").nth(1)).map(str::to_string) else {
                println!("{dir} SEAL {id}: not posed in the record");
                continue;
            };
            let Some(ty) = (0..cast.chars.types.len()).find(|&t| cast.chars.types[t].model_name.as_deref() == Some(mname.as_bytes())) else {
                println!("{dir} SEAL {id}: its model {mname} no type's");
                continue;
            };
            let rec = record::seal_pose_record(&log, id);
            let draws = pick_draws(&log, id, pv.clone());
            let lframes = look_frames(&log, id);
            let cones: std::collections::HashMap<usize, sim::sense::Cone> = senses.iter().filter(|s| s.id == id).map(|s| (s.frame, s.cone)).collect();
            let items: Vec<i32> = kits.get(&id).map(|k| k.1.items.iter().map(|i| i.id).collect()).unwrap_or_default();
            let mut setup = match Setup::load(&mut files, &ovl, &world, &eng.assets, "m51", &rec, &items, &model) {
                Ok(s) => s,
                Err(e) => {
                    println!("{dir} SEAL {id}: the setup refused: {e}");
                    continue;
                }
            };
            let Some(set) = setup.sets.find(&cast.chars.types[ty].anim_sets[0]) else { continue };
            setup.set = set;
            let cx = setup.ctx();
            let st = setup.statics(&cx);
            let mut col = sim::collide::Collide::new(&world, &eng.assets);
            col.materials = Some(&setup.mats);
            let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("VU0");
            // the seed: the first frame whose end, stacks and pose are all printed, the body awake after it
            // (after the mission's start: LoadVehicles' and OnMissionStart's writes on the body are not its tick's)
            // (the start's frames: sn3-meet6A's frame 34 rewrites the teammates' quaternion -- the same turn, its sign
            // flipped: LoadVehicles' place, not the body's tick; SOCOM_AB_SKIP frames past the machine's first tick)
            let skip: usize = std::env::var("SOCOM_AB_SKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
            let from = sim::play::mission_start(&rec).unwrap_or(0) + skip;
            let Some(at) = (from..rec.frames.len().saturating_sub(2)).find(|&i| {
                let f = &rec.frames[i];
                // ... and the next frame's start its end (nothing but the tick writes the place between)
                f.phases[4].as_ref().is_some_and(|e| rec.frames[i + 1].phases[0].as_ref().is_some_and(|a| bits(&a.pos) == bits(&e.pos) && bits(&a.quat) == bits(&e.quat)))
                    && f.machine[4].is_some()
                    && f.pose('d').is_some()
                    && rec.frames[i + 1].phases[0].as_ref().is_some_and(|a| a.thr.is_some() && a.do_post_tick == Some(true))
            }) else {
                println!("{dir} SEAL {id}: no frame to seed from");
                continue;
            };
            tried += 1;
            let r = run(&rec, &draws, &lframes, &cones, at, &st, &mut col, &mut vu0, gear, limit, false);
            let c = run(&rec, &draws, &lframes, &cones, at, &st, &mut col, &mut vu0, gear, limit, true);
            let ok = r.first_diff.is_none() && r.refused.is_none();
            held += ok as usize;
            if r.moved + r.turned > 0 {
                ctl_moving += 1;
                ctl_parted += c.first_diff.is_some() as usize;
            }
            println!(
                "{dir} SEAL {id} ({mname}) from frame {}: {} frames held (moved {}, turned {}, looks fed {} (SetDir {}/{}{}) ticking {}, placed by the controller {}; cones {:?}{}){}{}; control (zero throttles): {} frames{}",
                rec.frames[at].n,
                r.frames - r.first_diff.is_some() as usize,
                r.moved,
                r.turned,
                r.looks_fed,
                r.setdir.0,
                r.setdir.1,
                r.setdir.2.as_ref().map_or(String::new(), |d| format!(" first parting {d}")),
                r.looks_ticked,
                r.placed,
                r.cones,
                r.cone_diff.as_ref().map_or(String::new(), |d| format!(" first differing {d}")),
                r.first_diff.as_ref().map_or(String::new(), |(n, d)| format!("; PARTS at {n}: {d}")),
                r.refused.as_ref().map_or(String::new(), |(n, d)| format!("; refused at {n}: {d}")) + &r.end.map_or(String::new(), |(n, d)| format!("; the record ends at {n}: {d}")) + &r.stage.as_ref().map_or(String::new(), |(n, d)| format!("; first stage parting at {n}: {d}")),
                c.frames,
                c.first_diff.as_ref().map_or(String::new(), |(n, _)| format!(", parts at {n}")),
            );
        }
    }
    println!("aibody_record: {held} of {tried} SEALs held whole; the control parted on {ctl_parted} of the {ctl_moving} that moved or turned");
}
