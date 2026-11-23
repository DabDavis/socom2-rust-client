//! Lane loop: the player killed in first person -- the camera's way from first person into the death camera, held to
//! the port record **loop-diezoom-1** (socom-port `test/sim_combat_die_zoom.pad`: cb-die-1's pad with UP tapped
//! before the hits -- the first-person zoom state, 1.01 -- and `PLAT_CB_PLAYER_WEAK=1`, NOT the game, as cb-die-1;
//! `PLAT_CB_TRACE=1 SIM=1`). What runs (CZSealBody::OnDeath's local arm, then each frame FTSTick and
//! CameraZoom::Tick): OnDeath's SetCurZoomState(0) and SetZoom(1); CameraZoom's dead arm (goal 1 at 1e8 a second)
//! -- HandleNewZoom's own return, after which Tick still steps (the first dead frame: the current to 1) and calls
//! OnGoal (the second: the third-person view, the zoom off); FTSTick's view change puts the tether up the frame
//! after, and that frame's GetTetherCamPoints starts the death camera (SetDeathState(1): the record's first
//! `[cb] Dc`). Compared each frame from 30 frames before the death: the camera's mode, last mode, views and
//! CameraZoom (current, goal, increment, iszoom, goal hit, old view) and the aspect, against the next frame's e line
//! `cz`, bit for bit; and the death camera's first frame. Control: the dead arm returning from Tick (the old
//! `zoom_tick`: no step, no OnGoal) never leaves first person. SOCOM_FP_DIE overrides the record.

mod common;

use sim::camera::{Camera, KindRule, MODE_TETHER};
use sim::record::CamTrace;

fn load(c: &mut Camera, z: &CamTrace) {
    c.mode = z.mode as u8;
    c.last_mode = z.last_mode as u8;
    c.ctrl_view = z.view as u8;
    c.save_view = z.save_view as u8;
    let zm = &mut c.zoom;
    zm.current = z.cur;
    zm.goal = z.goal;
    zm.increment = z.inc;
    zm.iszoom = z.iszoom != 0;
    zm.goal_hit = z.goal_hit != 0;
    zm.oldview = z.old_view as u8;
    zm.aspect = z.aspect;
}

fn mine(c: &Camera) -> (i32, i32, i32, i32, u32, u32, u32, i32, i32, i32, u32) {
    let zm = &c.zoom;
    (c.mode as i32, c.last_mode as i32, c.ctrl_view as i32, c.save_view as i32, zm.current.to_bits(), zm.goal.to_bits(), zm.increment.to_bits(), zm.iszoom as i32, zm.goal_hit as i32, zm.oldview as i32, zm.aspect.to_bits())
}

fn theirs(z: &CamTrace) -> (i32, i32, i32, i32, u32, u32, u32, i32, i32, i32, u32) {
    (z.mode, z.last_mode, z.view, z.save_view, z.cur.to_bits(), z.goal.to_bits(), z.inc.to_bits(), z.iszoom, z.goal_hit, z.old_view, z.aspect.to_bits())
}

/// Runs the frames; `old_return`: the control (the dead arm leaving Tick). Returns (frames compared, differing, the
/// model's first tether frame).
fn run(frames: &[sim::record::Frame], d: usize, old_return: bool) -> (usize, usize, Option<usize>) {
    let cz = |i: usize| frames[i].phases[4].as_ref().and_then(|e| e.cz);
    let k0 = d.saturating_sub(30);
    let mut c = Camera::new(0.0, KindRule::Port);
    load(&mut c, &cz(k0).expect("the cz at the start"));
    c.zoom.vid_aspect = 1.0;
    let mut z = sim::zoom::Zoom { state: 1, prev: 0, echo: false, range: 1.01, iszooming: false, sniper_kicks: 0 };
    let (mut n, mut bad, mut tether) = (0, 0, None);
    for i in k0..frames.len() - 1 {
        if i == d {
            // OnDeath's local arm: m_iszooming, SetCurZoomState(0), SetZoom(1)
            z.iszooming = false;
            z.set_none(true);
            c.zoom.aspect = c.zoom.vid_aspect;
        }
        if tether.is_none() && c.mode_after_fts() == MODE_TETHER {
            tether = Some(i);
        }
        c.fts_tick(&[0.0; 16]);
        // Tick's own end (its mode's camera is not run here): m_camera_last_mode = m_camera_mode
        c.last_mode = c.mode;
        if old_return && i >= d {
            // the control: the dead arm's return out of Tick itself
            c.zoom.goal = 1.0;
            c.zoom.goal_hit = true;
            c.zoom.increment = 1e8;
        } else {
            c.zoom_tick(&mut z, i < d, frames[i].dt);
        }
        let Some(t) = cz(i + 1) else { continue };
        n += 1;
        if mine(&c) != theirs(&t) {
            bad += 1;
            if !old_return && bad <= 5 {
                eprintln!("frame {}: {:?} the port's {:?}", frames[i + 1].n, mine(&c), theirs(&t));
            }
        }
        if tether.is_some() && i > d + 4 {
            break;
        }
    }
    (n, bad, tether)
}

#[test]
fn fpdeath_record() {
    let rec = std::env::var("SOCOM_FP_DIE").unwrap_or_else(|_| format!("{}/.cache/socom-combat/loop-diezoom-1", std::env::var("HOME").unwrap()));
    let log = format!("{rec}/run.log");
    common::require_records("fpdeath_record", &rec);
    if !gamez::runlog::exists(&log) {
        return;
    }
    let text = String::from_utf8_lossy(&gamez::runlog::read(&log).expect("the record")).into_owned();
    // the death camera's first frame: the frame of the first `[cb] Dc`
    let mut cur = None;
    let mut first_dc = None;
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("[sim] F ") {
            cur = r.split_whitespace().next().and_then(|x| x.parse::<usize>().ok());
        } else if l.starts_with("[cb] Dc ") && first_dc.is_none() {
            first_dc = cur;
        }
    }
    let first_dc = first_dc.expect("a [cb] Dc line");
    let r = sim::record::parse(&text);
    let frames = r.frames;
    // the death: the frame before the first e line whose zoom state OnDeath put back (0, from first person)
    let at = |n: usize| frames.iter().position(|f| f.n == n);
    let d = frames
        .iter()
        .position(|f| f.phases[4].as_ref().and_then(|e| e.zs).is_some_and(|z| z.state == 0 && z.prev == 1))
        .expect("OnDeath's zoom state")
        - 1;
    let first_dc_i = at(first_dc).expect("the Dc frame");
    eprintln!("the death at frame {} (index {d}), the first Dc at frame {first_dc}", frames[d].n);
    let (n, bad, tether) = run(&frames, d, false);
    eprintln!("cz: {n} frames compared, {bad} differ; the model's tether at index {tether:?} (the Dc's {first_dc_i})");
    assert!(n >= 30, "too few frames compared");
    assert_eq!(bad, 0, "the camera's mode and zoom differ from the record");
    assert_eq!(tether, Some(first_dc_i), "the death camera's first frame");
    let (_, cbad, ctether) = run(&frames, d, true);
    eprintln!("control (the dead arm out of Tick): {cbad} differ, tether {ctether:?}");
    assert!(cbad > 0 && ctether.is_none(), "the control does not differ");
}
