//! A record replayed: the pad and the controller run free on the record's inputs (each frame's raw
//! stick bytes, button states and dT) from the first frame, compared with what the port computed.
//!
//! - **pad**: `CPad::Tick`'s sticks, every frame (CInput::Tick runs whether or not the scheduler
//!   does), against the `I` line's `m_220`, bit for bit.
//! - **ctrl**: on every frame the player's PreTick ran (an `a` line: the scheduler skips the entity
//!   tasks while the game is paused, the mission's opening map among it), ThrottlesPreTick and
//!   TickAimPitch, against that line's `thr` and `aim` -- the controller's state carried by this
//!   side from the first such frame (seeded from it), not re-read.
//!
//! Inputs taken from the record, not modelled: the kit's zoom, scope and binoculars and the
//! controller's menu state (the `a` line's gate), the SEAL's state (prone: the previous `e` line),
//! the sticks' types the front end's options left (the `P` lines).

use crate::ctrl::{AimLimits, Ctrl, Gate, Layout};
use crate::pad::Pad;
use crate::record::Record;

#[derive(Debug, Default)]
pub struct Report {
    pub frames: usize,
    pub pad_same: usize,
    pub pad_first_diff: Option<(usize, String)>,
    /// frames with the player's PreTick (an `a` line), after the seed
    pub ctrl_frames: usize,
    pub ctrl_same: usize,
    pub ctrl_first_diff: Option<(usize, String)>,
    /// the first frame this side would not take, and why: the comparison stops there
    pub refused: Option<(usize, &'static str)>,
    /// frames whose throttles were not all zero (that the comparison saw movement at all)
    pub ctrl_moving: usize,
    /// frames the pause menu flushed the pad (StopRumbler)
    pub pad_flushes: usize,
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

pub fn run(rec: &Record, layouts: &[Layout], aim: &AimLimits) -> Result<Report, String> {
    let k = rec.layout.as_ref().ok_or("no K line (the layout in use)")?;
    let layout = layouts
        .iter()
        .find(|l| k.len() >= 19 && l.bytes() == k[..19])
        .ok_or_else(|| format!("no controller.rdr layout has the record's bytes {k:02x?}"))?;
    let mut r = Report {
        frames: rec.frames.iter().take_while(|f| f.pad.is_some()).count(),
        ..Default::default()
    };
    let first = rec.frames.first().and_then(|f| f.pad.as_ref()).ok_or("no first pad")?;
    if first.raw != [128; 4] {
        return Err(format!(
            "the first frame's sticks are not centred ({:?}): the pad's history is unknown",
            first.raw
        ));
    }
    let mut pad = Pad::centred();
    // the sticks' types are the front end's (the options' tuners, the stick_preset valve): the
    // record's when it carries them, else ReadControlFile's
    for i in 0..2 {
        if let Some(t) = rec.stick_types[i] {
            pad.types[i] = t;
        }
    }
    let mut ctrl: Option<Ctrl> = None;
    let mut prone = false;
    let mut last_ms = None;
    for f in &rec.frames {
        let Some(p) = &f.pad else { break };
        let s = pad.tick(p.raw, f.dt);
        // what the record's I line shows (after the frame); the controller read `s` before
        let mut shown = s;
        // the pause menu opened this frame (hud_pausemenu.cpp: CSealCtrl::StopRumbler, then
        // SetMenuState(statePauseTestMenu) -- the HELP pop-ups): StopRumbler ticks the pad at dT 0
        // and CInput::Flush's CPad::Flush leaves m_220[0..3] = m_220[3] for the frame's record
        if p.menustate == Some(3) && last_ms.is_some_and(|m| m != 3) {
            let t = pad.tick(p.raw, 0.0);
            shown = [t[3]; 4];
            r.pad_flushes += 1;
        }
        last_ms = p.menustate;
        if bits(&shown) == bits(&p.sticks) {
            r.pad_same += 1;
        } else if r.pad_first_diff.is_none() {
            r.pad_first_diff = Some((f.n, format!("m_220 {:?}, the port's {:?} (raw {:?})", shown, p.sticks, p.raw)));
        }
        if let Some(a) = &f.phases[0] {
            let (Some(thr), Some(am), Some(g)) = (a.thr, a.aim, &a.gate) else {
                return Err(format!("frame {}: an a line without the controller's fields", f.n));
            };
            match &mut ctrl {
                None => {
                    ctrl = Some(Ctrl {
                        throttle: thr,
                        aim_pitch: am[0],
                        m_138: am[2],
                        look_latch: g.look_latch as u8,
                        ..Default::default()
                    });
                }
                Some(c) if r.refused.is_none() => {
                    let gate = Gate {
                        menu_up: (g.menustate > 1 && g.menustate < 6) || !g.input_enabled,
                        zoom: g.zoom,
                        binocs: g.binocs,
                        scope: g.scope,
                        prone,
                        // (lane pplayer3) the tilt's inputs: the a line's turn and m_1344
                        tilt: f.phases[0].as_ref().and_then(|a| {
                            let mut m = gamez::chars::IDENTITY;
                            gamez::chars::quat_to_matrix(&a.quat, &mut m);
                            Some(([-m[8], -m[9], -m[10]], a.pq.as_ref()?.m_1344))
                        }),
                        pitch_factor: f.options.map(|o| o.0),
                        eb8: g.eb8,
                        zoomval: g.zoomval,
                        bob: f.phases[0].as_ref().and_then(|a| a.zs.map(|z| (f.options.map(|o| o.1 && !g.eb8), z.state, a.st))),
                        netlife_up: None,
                    };
                    match c.throttles_pre_tick(layout, s, s, &p.state, &gate, aim, f.dt) {
                        Err(why) => r.refused = Some((f.n, why)),
                        Ok(()) => {
                            r.ctrl_frames += 1;
                            let mine = [&c.throttle[..], &[c.aim_pitch, c.m_138]].concat();
                            let port = [&thr[..], &[am[0], am[2]]].concat();
                            if bits(&mine) == bits(&port) && c.look_latch as i32 == g.look_latch {
                                r.ctrl_same += 1;
                            } else if r.ctrl_first_diff.is_none() {
                                r.ctrl_first_diff = Some((
                                    f.n,
                                    format!(
                                        "thr+aim+m_138 {mine:?} latch {}, the port's {port:?} latch {}",
                                        c.look_latch, g.look_latch
                                    ),
                                ));
                            }
                            if thr[..3].iter().any(|v| *v != 0.0) {
                                r.ctrl_moving += 1;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = &f.phases[4] {
            prone = e.st == 2;
        }
    }
    Ok(r)
}
