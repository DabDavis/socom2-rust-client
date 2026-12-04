//! Lane ai30: the death camera's VIEW held to cb-die-1 (socom-port branch combat, `PLAT_CB_PLAYER_WEAK=1`: see
//! deathcam_record.rs) -- `Camera::tick_dead`: GetThirdPersonCamPos on the SEAL followed as the tick starts, then
//! GetDeadCamPoints (UpdateDeathCamState with its Follow -- the killer, then the killed SEAL --, Follow's turns put
//! back, the look's turn by state and its pitch held by the SEAL now followed: -1..-0.2 once its OnDeath set
//! NETLIFE_DOWN), the point turned by SetRotate(DeltaAim, DeltaRot, 0) and carried by the SEAL now followed, the
//! look the same, the chords meeting characters. Compared each frame: `[cb] Dp` (the turned point and the rotation,
//! bit for bit), the camera's probes (`[di]`, fed back), and the eye of CheckDIShoot's `[sim] Ac` (written while the
//! player's camera follows the player: not in state 4). The camera runs from the record's first frame (its tether's
//! saved length and ease carried into the death). Negative controls: Follow not putting the turns back; the pitch
//! held to -1..1 whatever the SEAL's net life. SOCOM_CB_DIE overrides the record.

mod common;

use sim::camera::{Camera, DeadLook, Followed, KindRule};
use sim::camera_rec::{Fed, Fr};
use sim::deathcam::{DcIn, DeathCam, DeathK, Ev};
use std::collections::HashMap;

type P = [f32; 3];

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap()
}

/// A `[cb] Dc` line's fields (deathcam_record.rs's parse): the camera, the followed SEAL and its state, dT.
fn parse_dc(l: &str) -> (DeathCam, Option<u32>, i32, f32) {
    let t: Vec<&str> = l.split_whitespace().collect();
    let at = |tag: &str| t.iter().position(|x| *x == tag).unwrap() + 1;
    let id = |s: &str| s.parse::<i32>().ok().filter(|&v| v >= 0).map(|v| v as u32);
    let (fd, rb, bc) = (at("fd"), at("rb"), at("bc"));
    let c = DeathCam {
        state: t[at("st")].parse().unwrap(),
        time: hexf(t[at("t")]),
        timer: hexf(t[at("tm")]),
        flashcounter: t[at("fc")].parse().unwrap(),
        fade_out: hexf(t[fd]),
        faded: hexf(t[fd + 1]),
        fade_in: hexf(t[fd + 2]),
        next_rumble_time: hexf(t[rb]),
        next_rumble_time_scaler: hexf(t[rb + 1]),
        rumble_counter: t[rb + 2].parse().unwrap(),
        rumble_timer: hexf(t[rb + 3]),
        rumble_time: hexf(t[rb + 4]),
        rumble_time_scaler: hexf(t[rb + 5]),
        rumble_power: hexf(t[rb + 6]),
        rumble_power_scaler: hexf(t[rb + 7]),
        allow_control: t[at("al")] == "1",
        auto: t[at("au")] == "1",
        killed: id(t[at("kd")]),
        killer: id(t[at("kr")]),
        delta_rot: 0.0,
        delta_aim: 0.0,
    };
    (c, id(t[bc]), t[bc + 1].parse().unwrap(), hexf(t[at("dT")]))
}

fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// The SEAL `id` as the camera reads it from frame `f` (2 the player: the `e`/`Pd` lines; another: `[ai] N`).
fn followed(f: &Fr, id: u32, alive: bool) -> Option<Followed> {
    let (pos, quat, st, top, aim, root, player) = if id == 2 {
        (f.pos, f.quat, f.st, f.top_state, f.aim_pitch, f.root?, true)
    } else {
        let o = f.others.get(&id)?;
        // another SEAL's head: m_fwdlook's only writers are RotateHead's callers -- the SEAL's constructor (0),
        // TickAimPitch (the player's ThrottlesPreTick; the AI's controller does not run it) and the camera's
        // transitions (the player's): an AI's look is the identity whatever its controller's m_aimPitch
        (o.pos, o.quat, o.st, o.top_state, 0.0, o.root?, false)
    };
    // the frame the player dies its `e` line was printed before the hit (`[cb] h 2 .. alive 0`) and the death's push
    // (the top blend DIE, state 8) the camera then reads: taken from the hit line
    let top = if player && !alive && st != 8 { 8 } else { top };
    Some(Followed {
        node: sim::throw::node_matrix(&quat, pos),
        pos_w: pos,
        root,
        aim_pitch: aim,
        head_pitch: None,
        state: st,
        top_state: top,
        desired_peek: 2,
        is_player: player,
        alive,
        inwater: false,
        mounted_or_ladder: false,
        m_1344: [0.0, 1.0, 0.0],
        aim_point: [0.0; 3],
        fp_no_pullback: None,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    None,
    NoTurnReset,
    NoPitchHold,
}

struct Out {
    dead: usize,
    dead_same: usize,
    eyes: usize,
    eyes_same: usize,
    eyes_dead: usize,
    eyes_dead_same: usize,
    first: Option<String>,
    first_dead: Option<String>,
    states: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
fn run(frs: &[Fr], regions: &HashMap<(Vec<u8>, usize), u32>, vu0: &mut sim::body::Vu0, k: &DeathK, peek: f32, z: f32, ctl: Ctl) -> Out {
    let mut cam = Camera::new(peek, KindRule::Port);
    cam.offset_z_garbage = z;
    let mut out = Out { dead: 0, dead_same: 0, eyes: 0, eyes_same: 0, eyes_dead: 0, eyes_dead_same: 0, first: None, first_dead: None, states: vec![] };
    let mut alive: HashMap<u32, bool> = HashMap::new();
    let mut dc: Option<DeathCam> = None;
    let mut bc = 2u32;
    let mut gap = true;
    for (n, f) in frs.iter().enumerate() {
        // the killed SEAL's head turned by the death camera (HeadTurn: TickAimPitch on its controller, RotateHead)
        // before the look reads m_fwdlook: the aim the next frame's `e` line prints (not modelled here: fed)
        let next_aim = frs.get(n + 1).filter(|g| g.e_seen).map(|g| g.aim_pitch);
        for &(id, a) in &f.alive {
            alive.insert(id, a);
        }
        let is_alive = |id: u32| *alive.get(&id).unwrap_or(&true);
        let death = !f.dc.is_empty();
        if !death && f.ac.is_none() {
            gap = true;
            continue;
        }
        if gap && let Some(a) = &f.alt {
            cam.matrix[12] = a.set.tail[0];
            cam.matrix[13] = f32::MAX;
            cam.matrix[14] = a.set.tail[2];
        }
        gap = false;
        // past the end fade the exit's tick sets the state again (SetDeathState(1)): the run ends there
        if let (Some(c), true) = (&dc, death) {
            let (b, ..) = parse_dc(&f.dc[0]);
            if !c.allow_control && b.state == 1 && b.time == 0.0 {
                break;
            }
        }
        let Some(fl) = followed(f, bc, is_alive(bc)) else {
            out.first.get_or_insert(format!("frame {}: SEAL {bc} not in the record", f.n));
            break;
        };
        let mut w = Fed::new(&f.cam, if f.ac.is_some() { f.alt.as_ref() } else { f.hud_alt.as_ref() }, regions);
        let mut tr = sim::camera::Trace::default();
        let mut err: Option<String> = None;
        let r = {
            let (dc, bc, err, alive) = (&mut dc, &mut bc, &mut err, &alive);
            let mut step = || -> Result<DeadLook, &'static str> {
                let (b, b_bc, b_st, dt) = parse_dc(&f.dc[0]);
                let (a, ..) = parse_dc(&f.dc[1]);
                let c = dc.get_or_insert_with(|| b.clone());
                if b_bc != Some(*bc) {
                    err.get_or_insert(format!("the followed SEAL {:?}, ours {bc}", b_bc));
                }
                let i = DcIn { bc: Some(*bc), bc_state: b_st, last_hit_by: a.killer, controller: true, stick: [0.0; 2], fwdlook_x: 0.0, online: false, bc_is_player: true };
                let (r0, a0) = (c.delta_rot, c.delta_aim);
                let evs = c.update(k, &i, dt)?;
                let mut refollowed = false;
                for e in evs {
                    if let Ev::Follow { id, .. } = e {
                        *bc = id;
                        refollowed = true;
                        if ctl == Ctl::NoTurnReset {
                            (c.delta_rot, c.delta_aim) = (r0, a0);
                        }
                    }
                }
                let low = ctl != Ctl::NoPitchHold && !*alive.get(bc).unwrap_or(&true);
                let euler = c.look(dt, low, [0.0; 2])?;
                let mut fl = followed(f, *bc, *alive.get(bc).unwrap_or(&true)).ok_or("the SEAL followed not in the record")?;
                if *bc == 2
                    && let Some(a) = next_aim
                {
                    fl.aim_pitch = a;
                }
                Ok(DeadLook { followed: fl, refollowed, euler, watch: None })
            };
            if death { cam.tick_dead(vu0, &fl, &mut w, None, f.dt, 0.0, &mut tr, Some(&mut step)) } else { cam.tick(vu0, &fl, &mut w, None, f.dt, 0.0, &mut tr) }
        };
        if let Err(e) = r {
            out.first.get_or_insert(format!("frame {}: refused: {e}", f.n));
            break;
        }
        if let Some(c) = &dc
            && out.states.last() != Some(&c.state)
        {
            out.states.push(c.state);
        }
        let (probe, left) = w.first();
        let probe = probe.cloned().or(err).or((left > 0).then(|| format!("{left} probes unasked")));
        if death {
            out.dead += 1;
            let ok = match (&tr.dead, &f.dp) {
                (Some((p, rot)), Some((rp, _, rrot, _))) => bits(*p) == bits(*rp) && (0..16).all(|i| rot[i].to_bits() == rrot[i].to_bits() || (rot[i] == 0.0 && rrot[i] == 0.0)),
                _ => false,
            };
            if ok && probe.is_none() {
                out.dead_same += 1;
            } else if out.first_dead.is_none() {
                out.first_dead = Some(format!("frame {} (state {:?}, SEAL {bc}): probes {probe:?}; ours {:?} vs the record's {:?}", f.n, dc.as_ref().map(|c| c.state), tr.dead, f.dp));
            }
        }
        if let Some((eye, _)) = f.ac {
            out.eyes += 1;
            out.eyes_dead += death as usize;
            if bits(tr.eye) == bits(eye) && probe.is_none() {
                out.eyes_same += 1;
                out.eyes_dead_same += death as usize;
            } else if out.first.is_none() {
                out.first = Some(format!("frame {}: eye {:?} vs the record's {:?}; probes {probe:?}", f.n, tr.eye, eye));
            }
        }
    }
    out
}

#[test]
fn deathview_record() {
    let rec = std::env::var("SOCOM_CB_DIE").unwrap_or_else(|_| format!("{}/.cache/socom-combat/cb-die-1", std::env::var("HOME").unwrap()));
    let log = format!("{rec}/run.log");
    common::require_records("deathview_record", &rec);
    if !gamez::runlog::exists(&log) {
        return;
    }
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    // the lines the camera reads, kept as the log streams (2.2 GB unpacked)
    let t0 = std::time::Instant::now();
    let mut kept = String::new();
    {
        use std::io::BufRead;
        let r = gamez::runlog::open(&log).expect("the record");
        for l in r.split(b'\n') {
            let l = l.unwrap();
            let keep = l.starts_with(b"[sim] F ")
                || l.starts_with(b"[sim] e ")
                || l.starts_with(b"[sim] Pd ")
                || l.starts_with(b"[sim] Ac ")
                || l.starts_with(b"[cb] D")
                || l.starts_with(b"[cb] h ")
                || (l.starts_with(b"[di] ") && (l.starts_with(b"[di] A") || l.windows(3).any(|w| w == b" c ")))
                || (l.starts_with(b"[ai] ") && (l.windows(3).any(|w| w == b" e ") || l.windows(4).any(|w| w == b" Pd ")));
            if keep {
                kept.push_str(&String::from_utf8_lossy(&l));
                kept.push('\n');
            }
        }
    }
    let frs = sim::camera_rec::frames(&kept);
    drop(kept);
    println!("{} frames read in {:?}", frs.len(), t0.elapsed());
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let k = DeathK::read(&|a| ovl.ftscore.at(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))).expect("the statics");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let peek = Camera::peek_decay_rate(&mut files).unwrap_or(0.0);
    let regions = sim::camera_rec::regions(&world, &eng.assets);
    let z = std::env::var("DEATHVIEW_Z").ok().map_or(0.0, |s| s.parse().unwrap());
    let o = run(&frs, &regions, &mut vu0, &k, peek, z, Ctl::None);
    println!(
        "the death camera's view: {} of {} GetDeadCamPoints bit for bit (point, rotation, probes); eyes {} of {} ({} of {} in the death); states {:?}; first difference {:?}; in the death {:?}",
        o.dead_same, o.dead, o.eyes_same, o.eyes, o.eyes_dead_same, o.eyes_dead, o.states, o.first, o.first_dead
    );
    for (ctl, name) in [(Ctl::NoTurnReset, "Follow not putting the turns back"), (Ctl::NoPitchHold, "the pitch held to -1..1 whatever the net life")] {
        let c = run(&frs, &regions, &mut vu0, &k, peek, z, ctl);
        println!("  control ({name}): {} of {}; first {:?}", c.dead_same, c.dead, c.first_dead.map(|s| s.chars().take(160).collect::<String>()));
        assert!(c.dead_same < c.dead, "the control ({name}) must break a frame");
    }
    assert!(o.dead > 600, "the record's death camera ran {} frames", o.dead);
    // before the death the camera is camera_record's (frame 31 of cb-die-1: a feeler's mask 0x401 against the record's
    // 0x405 -- the see-regions, the eye equal -- not this test's)
    assert_eq!((o.dead_same, o.eyes_dead_same), (o.dead, o.eyes_dead), "the death camera's view differs from the record");
}
