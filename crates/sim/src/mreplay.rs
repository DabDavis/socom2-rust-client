//! The body's replay (lane S2): on every frame the player's PreTick ran, the body's steps held to
//! the record's phase lines. The controller's throttles are the record's `thr` -- `replay::run`
//! holds this side's to them on every one of those frames, so the chain is this side's from the
//! pad on.
//!
//! - **cuts**: [`body::pre_tick_cuts`] against the `a` line's `sthr`;
//! - **tick turn**: [`body::tick_turn_cut`] on this side's `m_23c` against the `b` line's;
//! - **velR**: `m_velR = (0, turn_maxrate * m_23c, 0)` (Tick; a blend's `m_drot` and the
//!   controller's fudge are zero but under a homing, refused) against the `b` line's `mv`;
//! - **quat**: `ComputeNextPosition`'s next quaternion, run free from the first ticked frame's `a`
//!   quaternion through this side's velR, against the `e` line's `m_quat` (func_005483D0 sets it
//!   from `m_next_quat`); and one step from the record's own (`quat_step`).
//!
//! - **velocity** (given the motion archives): GetVelocity over the `b` line's top-blend anims, Tick_0's
//!   quadrant hold (the `a` line's `quad`), the crawl's dpos -- against the `b` line's velM x and z;
//!   the scripts' frame counts and times against the record's;
//! - **step** (given the VU0 microcode): `m_next_velw = m_next_quat.Apply(velM)`, `m_f44 = * dT`;
//! - **pos**: the `e` line's x, z against `a`'s plus f44 -- a step-up or a wall (Hit1100/Hit1120,
//!   func_005483D0) shows here;
//! - **stance**: the stance button's statics and m_desiredState run free (`crate::stance`).
//!
//! Frames the body did not tick (`m_doPostTick` false: a mission camera) are counted, not compared.
//!
//! Inputs from the record, not modelled: the `cut` group (m_1368, m_f7c, the blend tests, CanTurn,
//! the ladder), the top blend's type and state and its anims (frame, weight, rate), the body's
//! state, the quadrant hold's values, the water.

use crate::body::{self, Quat};
use crate::record::Record;

#[derive(Debug, Default)]
pub struct Report {
    pub frames: usize,
    pub cut_same: usize,
    pub cut_first_diff: Option<(usize, String)>,
    pub tick_same: usize,
    pub tick_first_diff: Option<(usize, String)>,
    pub velr_same: usize,
    pub velr_first_diff: Option<(usize, String)>,
    pub quat_step_same: usize,
    pub quat_step_first_diff: Option<(usize, String)>,
    pub quat_same: usize,
    pub quat_first_diff: Option<(usize, String)>,
    /// frames whose turn was not zero (that the comparison saw a turn at all)
    pub turning: usize,
    /// the `b` line's anims whose script this side found with the record's frame count and time
    pub scripts_same: usize,
    pub scripts: usize,
    pub scripts_first_diff: Option<(usize, String)>,
    /// GetVelocity over the record's top-blend anims against the `b` line's velM, x and z (y is
    /// ComputeNextPosition's to zero); frames with a moving velM
    pub vel_same: usize,
    pub vel_first_diff: Option<(usize, String)>,
    pub vel_moving: usize,
    /// `m_next_velw = next_quat.Apply(velM)` and `m_f44 = m_next_velw * dT`, from the record's velM and
    /// next quaternion (the VU0 program 0x50)
    pub step_same: usize,
    /// frames whose body did not tick (`m_doPostTick` false): velocity, step and position not compared
    pub body_idle: usize,
    /// frames Tick skipped ComputeNextPosition on (`m_1060_bit11`)
    pub step_skipped: usize,
    pub step_first_diff: Option<(usize, String)>,
    /// the `e` line's position against `a`'s plus this side's f44 (x and z: the ground's height is
    /// the altitude's, not modelled); a difference is a collision or a slide
    pub pos_same: usize,
    pub pos_first_diff: Option<(usize, String)>,
    pub refused: Option<(usize, &'static str)>,
    /// the stance button's statics and m_desiredState (crate::stance), run free from the first
    /// frame's statics, against the `a` line's; presses seen; where the body's m_state changed
    pub stance_same: usize,
    pub stance_first_diff: Option<(usize, String)>,
    pub stance_refused: Option<(usize, &'static str)>,
    pub presses: usize,
    pub state_changes: Vec<(usize, i32, i32)>,
}

fn b3(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// The desired state the frame began with: the last frame's `e` line's (PostTick's).
fn last_desired(rec: &Record, n: usize) -> Option<i32> {
    let i = rec.frames.iter().position(|f| f.n == n)?;
    rec.frames[..i]
        .iter()
        .rev()
        .find_map(|f| f.phases[4].as_ref()?.stance.as_ref().map(|s| s.desired_state))
}

fn note(slot: &mut Option<(usize, String)>, n: usize, s: impl FnOnce() -> String) {
    if slot.is_none() {
        *slot = Some((n, s()));
    }
}

pub fn run(rec: &Record, turn_rate: f32) -> Report {
    run_with(rec, turn_rate, None, None)
}

/// [`run`] and, given the motion archives and the VU0 microcode, the velocity, step and position.
pub fn run_with(rec: &Record, turn_rate: f32, motion: Option<&gamez::motion::Motion>, mut vu0: Option<&mut body::Vu0>) -> Report {
    let mut r = Report::default();
    let mut quat: Option<Quat> = None;
    let mut btn: Option<crate::stance::Button> = None;
    let mut last_vel_m = [0.0f32; 3];
    let mut last_st: Option<i32> = None;
    for f in &rec.frames {
        let (Some(a), Some(b), Some(e)) = (&f.phases[0], &f.phases[1], &f.phases[4]) else {
            continue;
        };
        if r.refused.is_some() {
            break;
        }
        let (Some(thr), Some(cut), Some(top_a), Some(g)) = (a.thr, &a.cut, &a.top, &a.gate) else {
            r.refused = Some((f.n, "an a line without the thr/cut/top/gate groups (a record before lane S2)"));
            break;
        };
        r.frames += 1;
        // the stance button
        if let (Some(sa), Some(pad), None) = (&a.stance, &f.pad, r.stance_refused) {
            match &mut btn {
                None => btn = Some(crate::stance::Button::of(sa)),
                Some(bt) => {
                    let before = bt.ended;
                    let body = crate::stance::Body {
                        desired: last_desired(rec, f.n).unwrap_or(sa.desired_state),
                        top_state: top_a.state,
                        inwater: sa.inwater,
                        waterdepth: sa.waterdepth,
                        vel_m: last_vel_m,
                    };
                    let menu = g.menustate != 0;
                    match crate::stance::tick(bt, &body, menu, pad.state.get(6).copied().unwrap_or(0), sa.held) {
                        Err(why) => r.stance_refused = Some((f.n, why)),
                        Ok(d) => {
                            let _ = before;
                            if body.desired != d {
                                r.presses += 1;
                            }
                            let mine = (bt.peak.to_bits(), bt.ended, bt.armed, d);
                            let port = (sa.peak.to_bits(), sa.ended, sa.armed, sa.desired_state);
                            if mine == port {
                                r.stance_same += 1;
                            } else {
                                note(&mut r.stance_first_diff, f.n, || {
                                    format!("(peak, ended, armed, desired) {mine:?}, the port's {port:?}")
                                });
                            }
                        }
                    }
                }
            }
        }
        if let Some(ls) = last_st
            && ls != a.st
        {
            r.state_changes.push((f.n, ls, a.st));
        }
        last_st = Some(e.st);
        last_vel_m = e.vel_m;
        // PreTick's cuts
        let cuts = match body::pre_tick_cuts(thr, cut, a.st, top_a.state, g.eb8) {
            Ok(c) => c,
            Err(why) => {
                r.refused = Some((f.n, why));
                break;
            }
        };
        if b3(&cuts) == b3(&a.sthr) {
            r.cut_same += 1;
        } else {
            note(&mut r.cut_first_diff, f.n, || {
                format!("[m_23c, m_240, m_244] {cuts:?}, the port's {:?}", a.sthr)
            });
        }
        // Tick's turn cut
        let (Some(top_b), Some(cut_b), Some(mv)) = (&b.top, &b.cut, &b.mv) else {
            r.refused = Some((f.n, "a b line without top/cut/mv"));
            break;
        };
        let t23c = body::tick_turn_cut(cuts[0], top_b.anim_type, b.st, top_b.state, cut_b.blend_46);
        if t23c.to_bits() == b.sthr[0].to_bits() {
            r.tick_same += 1;
        } else {
            note(&mut r.tick_first_diff, f.n, || {
                format!("m_23c {t23c:?}, the port's {:?} (top {})", b.sthr[0], top_b.anim_type)
            });
        }
        if t23c != 0.0 {
            r.turning += 1;
        }
        // velR: (0, rate * m_23c, 0), unless a blend turns the body itself
        if cut_b.blend_eae0 {
            r.refused = Some((f.n, "the blend 0x3DEAE0 holds velR (Tick leaves it)"));
            break;
        }
        let vel_r = [0.0f32, turn_rate * t23c, 0.0];
        if b3(&vel_r) == b3(&mv.vel_r) {
            r.velr_same += 1;
        } else {
            note(&mut r.velr_first_diff, f.n, || format!("velR {vel_r:?}, the port's {:?}", mv.vel_r));
        }
        // the next quaternion: one step from the record's, and run free
        let step = body::next_quat(&Quat(a.quat), mv.vel_r, f.dt);
        if step.bits() == b3(&e.quat)[..] {
            r.quat_step_same += 1;
        } else {
            note(&mut r.quat_step_first_diff, f.n, || {
                format!("{:?}, the port's {:?}", step.0, e.quat)
            });
        }
        let q = body::next_quat(quat.as_ref().unwrap_or(&Quat(a.quat)), vel_r, f.dt);
        if q.bits() == b3(&e.quat)[..] {
            r.quat_same += 1;
        } else {
            note(&mut r.quat_first_diff, f.n, || format!("{:?}, the port's {:?}", q.0, e.quat));
        }
        quat = Some(q);
        let Some(m) = motion else { continue };
        // a body the controller did not tick (a mission camera, the controllers off): Tick returned
        // at once -- no anim step, no ComputeNextPosition
        if b.do_post_tick == Some(false) {
            r.body_idle += 1;
            continue;
        }
        // the scripts: frames and time as the record has them
        for an in &b.anims {
            r.scripts += 1;
            match body::script(m, an.script) {
                Some(c) if c.frames == an.frames && c.time.to_bits() == an.time.to_bits() => r.scripts_same += 1,
                c => note(&mut r.scripts_first_diff, f.n, || {
                    format!(
                        "script {}: frames/time {:?}, the port's {} {:?}",
                        an.script,
                        c.map(|c| (c.frames, c.time)),
                        an.frames,
                        an.time
                    )
                }),
            }
        }
        // the blend's velocity
        match body::blend_velocity(m, &b.anims, top_b.flags) {
            Some(v) => {
                // Tick_0's quadrant hold, as the frame began (the wall's from the last PrePostTick)
                let v = match &a.quad {
                    Some(q) => body::quadrant_hold(v, q),
                    None => v,
                };
                let mut v = if cut_b.stunned || cut_b.blend_eae0 { [0.0; 3] } else { v };
                // ComputeNextPosition's crawl: velM += the blend's dpos (0, 0, +-8 / LoopTime)
                if top_b.anim_type == 19 {
                    match b.anims.first().and_then(|rep| body::crawl_dpos(m, rep, top_b.flags)) {
                        Some(d) => v[2] += d,
                        None => {
                            r.refused = Some((f.n, "the crawl's representative script not found"));
                            break;
                        }
                    }
                }
                if v[0].to_bits() == b.vel_m[0].to_bits() && v[2].to_bits() == b.vel_m[2].to_bits() {
                    r.vel_same += 1;
                } else {
                    if std::env::var_os("SIM_DEBUG").is_some() {
                        eprintln!(
                            "vel {} top {} st {} fl {:x} mine {v:?} port {:?} an {:?}",
                            f.n,
                            top_b.anim_type,
                            top_b.state,
                            top_b.flags,
                            b.vel_m,
                            b.anims.iter().map(|a| (a.script, a.frame, a.playback, a.wt)).collect::<Vec<_>>()
                        );
                    }
                    note(&mut r.vel_first_diff, f.n, || {
                        format!(
                            "velM {v:?}, the port's {:?} (top {}, anims {:?})",
                            b.vel_m, top_b.anim_type, b.anims
                        )
                    });
                }
            }
            None => note(&mut r.vel_first_diff, f.n, || format!("no velocity (anims {:?})", b.anims)),
        }
        if b.vel_m != [0.0; 3] {
            r.vel_moving += 1;
        }
        // the step (none when Tick skipped ComputeNextPosition: m_next_velw and m_f44 stay the last's)
        let Some(vu) = vu0.as_deref_mut() else { continue };
        if b.quad.as_ref().is_some_and(|q| q.skip_move) {
            r.step_skipped += 1;
            continue;
        }
        let Some(nv) = vu.apply(&Quat(mv.next_quat), b.vel_m) else {
            r.refused = Some((f.n, "the VU0 program did not run"));
            break;
        };
        let f44 = nv.map(|x| x * f.dt);
        if b3(&nv) == b3(&mv.next_velw) && b3(&f44) == b3(&mv.f44) {
            r.step_same += 1;
        } else {
            if std::env::var_os("SIM_DEBUG").is_some() {
                eprintln!(
                    "step {} top {} velM {:?} nv {nv:?} port {:?} 1350 {:?} 133c {}",
                    f.n, top_b.anim_type, b.vel_m, mv.next_velw, mv.m_1350, mv.m_133c
                );
            }
            note(&mut r.step_first_diff, f.n, || {
                format!("next_velw {nv:?} f44 {f44:?}, the port's {:?} {:?}", mv.next_velw, mv.f44)
            });
        }
        let p = [a.pos[0] + f44[0], a.pos[2] + f44[2]];
        if p[0].to_bits() == e.pos[0].to_bits() && p[1].to_bits() == e.pos[2].to_bits() {
            r.pos_same += 1;
        } else {
            note(&mut r.pos_first_diff, f.n, || {
                format!("x z {p:?}, the port's {:?} (a {:?})", e.pos, a.pos)
            });
        }
    }
    r
}
