//! Lane S13: the follow's sight test, the alert record's tick and the AI's way past another SEAL --
//! written from the decomp and held to socom-port lane S13's trace lines (PLAT_AI_TRACE=1):
//!
//! - `func_005FD150` (ai/seal_aifollow.cpp: whether an entity sees the SEAL -- its range test, then the
//!   segment from the SEAL to the point its mode sends it to against the entity's view wedge,
//!   `func_005FE1F0` over `func_005FE4C0`'s three edges), `[ai] <id> M`; and MasterSees' gate
//!   (`func_005FAE70`'s inline: the master the player, offline, the duck switch off, and with the team
//!   bit 0x20000 the master's weapon in state 1), `[ai] <id> fg`.
//! - `func_00556370` (gamez/zseal/seal_ai.cpp: the alert record's tick -- dropped while the state on top
//!   refuses it, on a ladder or in a group; by level once its time passes the limit: 1 the follow step
//!   or the avoid state or the way past the SEAL met, 4 the cells marked and a recovery, 2 a recovery or
//!   the record dropped; the decay after data_006504B8 ticks), `[ai] <id> L`.
//! - `func_00557190` (the way past another: the player both moving answers true; else whichever moves
//!   tested against the other's place, the turn found handed to the fudge velocity; two AIs moving the
//!   same way, the faster slowed), `[ai] <id> Y`.
//!
//! What a function asks of the AI-state machine it does not own -- whether a push succeeded
//! (CanPushAiState), the path a recovery trims -- is the record's; where the tick needs one of those
//! it says so.
use crate::alert::{self, Alert};
use crate::record::hexf;

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// CPnt3D::Normalize: x * (1 / len) each, a zero vector left; the length handed back.
fn normalize(p: &mut V3) -> f32 {
    let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    if l != 0.0 {
        let inv = 1.0 / l;
        *p = [p[0] * inv, p[1] * inv, p[2] * inv];
    }
    l
}
fn sign(x: f32) -> f32 {
    if x >= 0.0 { 1.0 } else { -1.0 }
}

fn f3(t: &[&str], i: usize) -> Option<V3> {
    Some([hexf(t.get(i)?)?, hexf(t.get(i + 1)?)?, hexf(t.get(i + 2)?)?])
}
fn at<'a>(t: &'a [&'a str], k: &str) -> Option<usize> {
    t.iter().position(|x| *x == k)
}

// ---- the sight test ------------------------------------------------------------------------------

/// func_005FD150's function-local statics (the decomp's byte-exact initialisers, .data 0x650C50-0x650C68)
/// and its guarded spread, tanf(40 degrees).
#[derive(Clone, Copy, Debug)]
pub struct SightConsts {
    pub range_far: f32,
    pub range_near: f32,
    pub back: f32,
    pub slack: f32,
    pub spread: f32,
}

impl Default for SightConsts {
    fn default() -> Self {
        SightConsts {
            range_far: 100.0,
            range_near: 40.0,
            back: 20.0,
            slack: 1.25,
            spread: f32::from_bits(0x3F32_B8C2).tan(),
        }
    }
}

/// `func_005FE4C0`: a segment against a triangle's edge in the XZ plane -- 0 both ends outside the
/// edge's line, 1 both inside, else 3 when the edge's ends straddle the segment's line too, 0 otherwise
/// (the tolerance an unsigned zero: each compare against 0.0).
pub fn edge(e0: V3, e1: V3, s0: V3, s1: V3) -> i32 {
    let nz = e0[0] - e1[0];
    let nx = e1[2] - e0[2];
    let d1 = sub(s1, e1);
    let d0 = sub(s0, e1);
    let a = nx * d1[0] + nz * d1[2];
    let b = nx * d0[0] + nz * d0[2];
    if a < 0.0 && b < 0.0 {
        return 0;
    }
    if !(a <= 0.0) && !(b <= 0.0) {
        return 1;
    }
    let nz = s0[0] - s1[0];
    let nx = s1[2] - s0[2];
    let d2 = sub(e1, s1);
    let d3 = sub(e0, s1);
    let a = nx * d2[0] + nz * d2[2];
    let b = nx * d3[0] + nz * d3[2];
    if a < 0.0 && b < 0.0 {
        return 0;
    }
    if !(a <= 0.0) && !(b <= 0.0) {
        return 0;
    }
    3
}

/// `func_005FE1F0`: whether the segment a-b (taken from `origin`) crosses the wedge laid along `dir`:
/// its apex `back` behind, its far edge `len` ahead and `len * spread` to either side.
pub fn wedge(origin: V3, dir: V3, a: V3, b: V3, len: f32, back: f32, spread: f32) -> bool {
    let side = [-dir[2], 0.0, dir[0]];
    let t0 = mul(dir, -back);
    let w = len * spread;
    let t1 = add(mul(dir, len), mul(side, w));
    let t2 = sub(mul(dir, len), mul(side, w));
    let s0 = sub(a, origin);
    let s1 = sub(b, origin);
    let mut n = edge(t0, t1, s0, s1);
    if n < 3 {
        n += edge(t1, t2, s0, s1);
        if n < 3 {
            n += edge(t2, t0, s0, s1);
        }
    }
    n >= 3
}

/// One `[ai] <id> M` line: func_005FD150's call -- its arguments, what it read, its answer.
#[derive(Clone, Debug, Default)]
pub struct SightLine {
    pub e: u32,
    pub b: bool,
    pub dist: f32,
    /// 1 MasterSees (func_005FAE70), 2 func_005FD3E0 (PreTick's, the player)
    pub caller: u8,
    /// None: no entity
    pub st4: Option<bool>,
    pub cell_inside: bool,
    pub e_loc: u32,
    pub weapon_state: i32,
    pub dir: V3,
    pub follow_mode: i32,
    pub has_point: bool,
    pub point: V3,
    pub point_loc: u32,
    pub spos: V3,
    pub epos: V3,
    pub r: bool,
}

pub fn parse_m(t: &[&str]) -> Option<SightLine> {
    let int = |s: &str| s.parse::<i64>().ok();
    let mut m = SightLine {
        e: int(t.first()?)? as u32,
        b: *t.get(1)? == "1",
        dist: hexf(t.get(2)?)?,
        caller: int(t.get(3)?)? as u8,
        r: *t.last()? == "1",
        ..Default::default()
    };
    if let Some(i) = at(t, "st4") {
        let hx = |s: &str| u32::from_str_radix(s, 16).ok();
        m.st4 = Some(*t.get(i + 1)? != "0");
        m.cell_inside = *t.get(at(t, "ci")? + 1)? != "0";
        m.e_loc = hx(t.get(at(t, "mvl")? + 1)?)?;
        m.weapon_state = int(t.get(at(t, "ws")? + 1)?)? as i32;
        m.dir = f3(t, at(t, "dir")? + 1)?;
        m.follow_mode = int(t.get(at(t, "fm")? + 1)?)? as i32;
        m.has_point = *t.get(at(t, "pr")? + 1)? != "0";
        m.point = f3(t, at(t, "pt")? + 1)?;
        m.point_loc = hx(t.get(at(t, "loc")? + 1)?)?;
        m.spos = f3(t, at(t, "sp")? + 1)?;
        m.epos = f3(t, at(t, "ep")? + 1)?;
    }
    Some(m)
}

/// `func_005FD150` from what it read (the M line's inputs): true without an entity or with the AI's SEAL
/// in state 4; else the range -- 40 inside the entity's cell's map, else 100, halved with its weapon in
/// state 2 -- and past it by a quarter (the caller allowing) true; else no point for the mode true...
/// no: func_005FD460's answer, and with a point the segment from the SEAL to it not in the entity's wedge.
pub fn sight(k: &SightConsts, m: &SightLine) -> bool {
    let Some(st4) = m.st4 else { return true };
    if st4 {
        return true;
    }
    let mut range = if m.cell_inside { k.range_near } else { k.range_far };
    if m.weapon_state == 2 {
        range *= 0.5;
    }
    if !(m.dist <= range * k.slack) && m.b {
        return true;
    }
    let mut r = m.has_point;
    if r {
        r = !wedge(m.epos, m.dir, m.spos, m.point, range, k.back, k.spread);
    }
    r
}

/// One `[ai] <id> fg` line: MasterSees' gate.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gate {
    pub master: u32,
    pub is_player: bool,
    pub online: bool,
    pub duck: bool,
    pub team: u32,
    pub master_weapon: i32,
}

pub fn parse_fg(t: &[&str]) -> Option<Gate> {
    let int = |s: &str| s.parse::<i64>().ok();
    Some(Gate {
        master: int(t.first()?)? as u32,
        is_player: *t.get(1)? != "0",
        online: *t.get(2)? != "0",
        duck: *t.get(3)? != "0",
        team: u32::from_str_radix(t.get(4)?, 16).ok()?,
        master_weapon: int(t.get(5)?)? as i32,
    })
}

impl Gate {
    /// whether MasterSees asks func_005FD150 at all (else it answers true)
    pub fn asks(&self) -> bool {
        self.master != 0
            && self.is_player
            && !self.online
            && !self.duck
            && (self.team & 0x20000 == 0 || self.master_weapon == 1)
    }
}

// ---- the way past another --------------------------------------------------------------------------

/// func_00557190's statics (the decomp's initialisers) and AvoidPoint's.
const S_STILL: f32 = 25.0;
const S_ROOM: f32 = 20.0;
const S_SLOW: f32 = 0.95;
const S_SCALE: f32 = 1.0;
const S_REACH: f32 = 20.0;
const S_SIDE: f32 = 0.45;

/// `ai::is_moving`: the velocity's square above the speed squared.
pub fn is_moving(v: V3, speed_sq: f32) -> bool {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > speed_sq
}

/// `ai::get_clock_direction` (ai_util.cpp): a direction in the listener's frame (forward -z) as an hour 1-12 -- the
/// sector by |x| against 0.2833 and 0.708, the far sides by z against -0.2833 (the same test behind as ahead).
pub fn get_clock_direction(d: V3) -> i32 {
    let ax = d[0].abs();
    let right = d[0] > 0.0;
    let pick = |a: i32, b: i32| if right { a } else { b };
    if d[2] < 0.0 {
        if ax <= 0.2833 {
            12
        } else if ax <= 0.708 {
            pick(1, 11)
        } else if d[2] > -0.2833 {
            pick(2, 10)
        } else {
            pick(3, 9)
        }
    } else if ax <= 0.2833 {
        6
    } else if ax <= 0.708 {
        pick(5, 7)
    } else if d[2] > -0.2833 {
        pick(4, 8)
    } else {
        pick(3, 9)
    }
}

/// (lane n48) CSealCtrlAi::EnemyCallout's sound with the player (seal_sensors.cpp, OVL2 0x5C9930; a Navy SEAL's call
/// -- OnSetTargetVisible passes ftsGetPlayer() only to one): the enemy (a SEAL, m_type 2) held by the player (its own
/// CTarget's 0x200) is CHRSND_TANGO_MOVING (39) when `is_moving(m_velW, moving_speed 800)`, else ENEMY_SIGHTED (62);
/// not held, its place on the player's clock -- `e.m_posW - player.m_posW` normalised, turned into the player's frame
/// by the conjugate of `m_quat` (CQuat::Apply: `apply`), high when y > 0.15, y zeroed and normalised again, the hour
/// + 14 (TANGO_ONE_OCLOCK 15 .. TANGO_TWELVE_OCLOCK 26), + 12 more when high (27 .. 38).
pub fn enemy_callout_sound(held: bool, e_pos: V3, e_vel: V3, p_pos: V3, p_quat: [f32; 4], apply: &mut dyn FnMut(&crate::body::Quat, V3) -> Option<V3>) -> Option<usize> {
    if held {
        return Some(if is_moving(e_vel, 800.0) { 39 } else { 62 });
    }
    let n = crate::accuracy::normalize;
    let d = n([e_pos[0] - p_pos[0], e_pos[1] - p_pos[1], e_pos[2] - p_pos[2]]);
    let q = crate::body::Quat([-p_quat[0], -p_quat[1], -p_quat[2], p_quat[3]]);
    let d = apply(&q, d)?;
    let high = d[1] > 0.15;
    let d = n([d[0], 0.0, d[2]]);
    let mut clock = get_clock_direction(d) + 14;
    if high {
        clock += 12;
    }
    Some(clock as usize)
}

/// AvoidPoint (func_00557190's inline): whether the mover's path ahead passes within reach of a point,
/// the turn handed back -- across the path, or turned about by the point's side.
fn avoid_point(pos: V3, dir: V3, radius: f32, pt: V3, turn: bool) -> Option<V3> {
    let side = [-dir[2], 0.0, dir[0]];
    let p = [pt[0], 0.0, pt[2]];
    let q = [pos[0], 0.0, pos[2]];
    let mut d = sub(p, q);
    d[1] = 0.0;
    normalize(&mut d);
    let dt = dot(d, side);
    let mut ahead = add(q, mul(dir, radius));
    let mut aside = add(q, mul(side, S_SIDE * (radius * sign(dt))));
    aside[1] = 0.0;
    ahead[1] = 0.0;
    let g = sub(ahead, aside);
    let h = [-g[2], 0.0, g[0]];
    let (on, _, dist) = crate::ai::dist_to_vector(p, aside, ahead);
    if on && dist < S_REACH {
        Some(if turn { mul(h, sign(dt)) } else { g })
    } else {
        None
    }
}

/// CAiMover: the place, the heading flattened and normalised.
fn mover(vel: V3) -> V3 {
    let mut d = [vel[0], 0.0, vel[2]];
    normalize(&mut d);
    d
}

/// One `[ai] <id> Y` line.
#[derive(Clone, Debug, Default)]
pub struct WayLine {
    pub other: u32,
    pub mv: V3,
    pub ov: V3,
    pub mp: V3,
    pub op: V3,
    pub player: bool,
    pub ai: bool,
    pub t0: f32,
    pub o0: f32,
    pub r: bool,
    pub thg0: f32,
    pub fudge: V3,
}

pub fn parse_y(t: &[&str]) -> Option<WayLine> {
    Some(WayLine {
        other: t.first()?.parse().ok()?,
        mv: f3(t, at(t, "mv")? + 1)?,
        ov: f3(t, at(t, "ov")? + 1)?,
        mp: f3(t, at(t, "mp")? + 1)?,
        op: f3(t, at(t, "op")? + 1)?,
        player: *t.get(at(t, "pl")? + 1)? != "0",
        ai: *t.get(at(t, "ai")? + 1)? != "0",
        t0: hexf(t.get(at(t, "t0")? + 1)?)?,
        o0: hexf(t.get(at(t, "o0")? + 1)?)?,
        r: *t.get(at(t, "r")? + 1)? != "0",
        thg0: hexf(t.get(at(t, "thg0")? + 1)?)?,
        fudge: f3(t, at(t, "fv")? + 1)?,
    })
}

/// What func_00557190 did: its answer, the forward throttle goal it set (the slowing), the fudge
/// velocity it set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub r: bool,
    pub thg0: Option<f32>,
    pub fudge: Option<V3>,
}

/// `func_00557190` from the Y line's inputs.
pub fn way_past(y: &WayLine) -> Way {
    let me = is_moving(y.mv, S_STILL);
    let other = is_moving(y.ov, S_STILL);
    let radius = S_ROOM;
    let mut w = Way {
        r: false,
        thg0: None,
        fudge: None,
    };
    let mine = |turn_found: Option<V3>| turn_found.map(|v| mul(v, S_SCALE));
    if y.player {
        if me && other {
            w.r = true;
        } else if me {
            if let Some(v) = mine(avoid_point(y.mp, mover(y.mv), radius, y.op, false)) {
                w.fudge = Some(v);
            }
        } else if other && let Some(v) = mine(avoid_point(y.op, mover(y.ov), radius, y.mp, true)) {
            w.fudge = Some(v);
            w.r = true;
        }
    } else if y.ai {
        if me && other {
            let d = sub(y.op, y.mp);
            if dot(y.mv, y.ov) > 0.0 {
                if dot(d, y.mv) > 0.0 && y.t0 > y.o0.abs() {
                    w.thg0 = Some(y.t0 * S_SLOW);
                }
            } else if let Some(v) = mine(avoid_point(y.op, mover(y.ov), radius, y.mp, true)) {
                w.fudge = Some(v);
                w.r = true;
            }
        } else if me {
            if let Some(v) = mine(avoid_point(y.mp, mover(y.mv), radius, y.op, false)) {
                w.fudge = Some(v);
                w.r = true;
            }
        } else if other && let Some(v) = mine(avoid_point(y.op, mover(y.ov), radius, y.mp, true)) {
            w.fudge = Some(v);
            w.r = true;
        }
    }
    w
}

// ---- the alert record's tick ---------------------------------------------------------------------

/// func_00556370's tunings (OVL2 data): the limit's two ends (0x6504E0 at full throttle, 0x6504E8 at
/// rest), level 1's and 4's waits (0x6504F0, 0x6504F8), the follow step's cells (0x650500), the
/// recovery's trim (0x650508), the decay's tick count (0x6504B8), the met SEAL's stillness (0x64FFA0).
#[derive(Clone, Copy, Debug)]
pub struct TickConsts {
    pub lo: f32,
    pub hi: f32,
    pub wait1: f32,
    pub wait4: f32,
    pub follow_cells: i32,
    pub trim: i32,
    pub decay_ticks: i32,
    pub still: f32,
}

impl TickConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<TickConsts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| <[u8; 4]>::try_from(b).unwrap());
        let f = |va: u32| w(va).map(f32::from_le_bytes);
        let i = |va: u32| w(va).map(i32::from_le_bytes);
        Some(TickConsts {
            lo: f(0x0065_04E0)?,
            hi: f(0x0065_04E8)?,
            wait1: f(0x0065_04F0)?,
            wait4: f(0x0065_04F8)?,
            follow_cells: i(0x0065_0500)?,
            trim: i(0x0065_0508)?,
            decay_ticks: i(0x0065_04B8)?,
            still: f(0x0064_FFA0)?,
        })
    }
}

/// The cause's fields on an L line (`w`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Who {
    pub id: u32,
    pub kind: i32,
    pub alive: bool,
    pub player: bool,
    pub ai: bool,
    pub pos: V3,
    pub vel: V3,
    pub loc: u32,
}

/// One `[ai] <id> L` line: func_00556370's inputs and what it left.
#[derive(Clone, Debug, Default)]
pub struct TickLine {
    pub before: Alert,
    pub v38: bool,
    pub ladder: bool,
    pub group: bool,
    pub clock: f32,
    pub thr: [f32; 2],
    pub top: i32,
    pub stack: Vec<i32>,
    pub map_loc: u32,
    pub who: Option<Who>,
    /// func_005FD620's answer, its cell and point; FollowMode
    pub follow_point: (bool, u32, V3),
    pub follow_mode: i32,
    pub r: bool,
    pub after: Alert,
    pub top_after: i32,
    pub stack_after: Vec<i32>,
    pub mode_after: i32,
    pub collide_after: bool,
    pub goal_pos_after: bool,
    pub path_after: i32,
}

fn alert_fields(t: &[&str], i: usize) -> Option<Alert> {
    let int = |k: usize| t.get(i + k).and_then(|x| x.parse::<i64>().ok());
    Some(Alert {
        time: hexf(t.get(i)?)?,
        amount: hexf(t.get(i + 1)?)?,
        level: int(2)? as u8,
        c: int(3)? as i32,
        m10: hexf(t.get(i + 4)?)?,
        mode: int(5)? as u8,
        loc: u32::from_str_radix(t.get(i + 6)?, 16).ok()?,
        who: int(7)? as u32,
        avoid: int(8)? as u8,
    })
}

fn stack_at(t: &[&str], i: usize) -> (Vec<i32>, usize) {
    // `n <size> s <kinds...>`
    let n = t.get(i + 1).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let v = (0..n).filter_map(|k| t.get(i + 3 + k).and_then(|x| x.parse().ok())).collect();
    (v, i + 3 + n)
}

pub fn parse_l(t: &[&str]) -> Option<TickLine> {
    let int = |s: &str| s.parse::<i64>().ok();
    let bar = at(t, "|")?;
    let (h, a) = (&t[..bar], &t[bar + 1..]);
    let mut l = TickLine {
        before: alert_fields(h, 0)?,
        v38: *h.get(at(h, "v38")? + 1)? == "1",
        ladder: *h.get(at(h, "m7")? + 1)? != "0",
        group: *h.get(at(h, "grp")? + 1)? != "0",
        clock: hexf(h.get(at(h, "ck")? + 1)?)?,
        ..Default::default()
    };
    let i = at(h, "thr")?;
    l.thr = [hexf(h.get(i + 1)?)?, hexf(h.get(i + 2)?)?];
    l.top = int(h.get(at(h, "top")? + 1)?)? as i32;
    l.stack = stack_at(h, at(h, "n")?).0;
    l.map_loc = u32::from_str_radix(h.get(at(h, "ml")? + 1)?, 16).ok()?;
    let w = at(h, "w")?;
    if h.get(w + 1) != Some(&"-") {
        l.who = Some(Who {
            id: int(h.get(w + 1)?)? as u32,
            kind: int(h.get(w + 2)?)? as i32,
            alive: *h.get(w + 3)? != "0",
            player: *h.get(w + 4)? != "0",
            ai: *h.get(w + 5)? != "0",
            pos: f3(h, w + 6)?,
            vel: f3(h, w + 9)?,
            loc: u32::from_str_radix(h.get(w + 12)?, 16).ok()?,
        });
    }
    let fp = at(h, "fp")?;
    l.follow_point = (*h.get(fp + 1)? != "0", u32::from_str_radix(h.get(fp + 2)?, 16).ok()?, f3(h, fp + 3)?);
    l.follow_mode = int(h.get(at(h, "fm")? + 1)?)? as i32;
    l.r = *a.get(at(a, "r")? + 1)? == "1";
    l.after = alert_fields(a, at(a, "r")? + 2)?;
    l.top_after = int(a.get(at(a, "top")? + 1)?)? as i32;
    l.stack_after = stack_at(a, at(a, "n")?).0;
    l.mode_after = int(a.get(at(a, "md")? + 1)?)? as i32;
    l.collide_after = *a.get(at(a, "col")? + 1)? != "0";
    l.goal_pos_after = *a.get(at(a, "gpv")? + 1)? != "0";
    l.path_after = int(a.get(at(a, "path")? + 1)?)? as i32;
    Some(l)
}

/// What func_00556370 did, as far as it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct TickOut {
    pub r: bool,
    pub after: Alert,
    /// SetDoAiMapCollide(true) asked
    pub collide: bool,
    /// the state pushed (3 avoid, 16 path recover) and whether it took (the record's: CanPushAiState)
    pub push: Option<(i32, bool)>,
    /// the way past the SEAL asked (func_00557190: its answer is the caller's)
    pub way: bool,
    /// level 1's follow step: 3 FollowRouteBack (the path), 4/5 the goal cleared
    pub follow_step: Option<i32>,
    /// lane S36: the recovery's path trim asked (func_00604390 or DropRoute on a followed path: the path's -- its
    /// points past the record's last two are not traced -- not written); the record's reset follows it either way
    pub path_trim: bool,
}

/// AI_STATE_AVOID, AI_STATE_PATHRECOVER
pub const AVOID: i32 = 3;
pub const PATHRECOVER: i32 = 16;

/// `func_00556370` from the L line's inputs: `way` func_00557190's answer (None: refused when asked),
/// whether a push took is the record's (the stack after): [`alert_tick_with`] makes it ours.
pub fn alert_tick(
    k: &TickConsts,
    l: &TickLine,
    dt: f32,
    way: Option<bool>,
    ak: &alert::Consts,
) -> Result<TickOut, &'static str> {
    alert_tick_with(k, l, dt, way, ak, None)
}

/// [`alert_tick`] with the push's answer ours (lane S15): `can_push(kind)` is CanPushAiState(kind, 0)
/// (`crate::stack::can_push` over the stack before the tick) -- None takes the record's stack after.
pub fn alert_tick_with(
    k: &TickConsts,
    l: &TickLine,
    dt: f32,
    way: Option<bool>,
    ak: &alert::Consts,
    can_push: Option<&dyn Fn(i32) -> Result<bool, &'static str>>,
) -> Result<TickOut, &'static str> {
    let mut a = l.before;
    let mut o = TickOut {
        r: false,
        after: a,
        collide: false,
        push: None,
        way: false,
        follow_step: None,
        path_trim: false,
    };
    if !l.v38 || l.ladder || l.group {
        a.reset(l.clock);
        o.after = a;
        return Ok(o);
    }
    let t = if a.level == 0 { 0.0 } else { l.clock - a.time };
    let th = if l.thr[0] >= l.thr[1] { l.thr[0] } else { l.thr[1] };
    let limit = k.hi * (1.0 - th) + k.lo * th;
    a.m10 = limit;
    let mut recover = false;
    let mut reset = false;
    let avoid = a.avoid;
    // the state stack's answer to a push: what the record's stack holds after
    let pushed = |kind: i32| -> Result<bool, &'static str> {
        match can_push {
            Some(f) => f(kind),
            None => Ok(l.top_after == kind && l.stack_after.len() > l.stack.len()),
        }
    };
    match a.level {
        1 => {
            if a.who != 0 {
                let w = l.who.ok_or("the cause's fields")?;
                if w.kind != 2 || !w.alive {
                    a.reset(l.clock);
                }
            }
            if a.who != 0 && !(t <= k.wait1) {
                o.collide = true;
                let w = l.who.ok_or("the cause's fields")?;
                let mut done = false;
                if !is_moving(w.vel, k.still) && l.follow_point.0 {
                    let steps = alert::cell_steps(w.loc, l.follow_point.1);
                    if steps <= k.follow_cells {
                        match l.follow_mode {
                            3 => o.follow_step = Some(3),
                            4 | 5 => {
                                done = true;
                                o.follow_step = Some(4);
                            }
                            _ => {}
                        }
                    }
                }
                if !done {
                    if avoid != 0 {
                        if !(t <= limit) {
                            let ok = pushed(AVOID)?;
                            o.push = Some((AVOID, ok));
                            if ok {
                                o.r = true;
                            }
                            a.avoid = 0;
                        }
                    } else {
                        o.way = true;
                        o.r = way.ok_or("the way past (func_00557190)")?;
                    }
                }
            }
        }
        4 => {
            if !(t <= k.wait4) {
                o.collide = true;
                recover = true;
            }
        }
        2 => {
            if !(t <= limit) {
                o.collide = true;
                if alert::cell_steps(l.map_loc, a.loc) > 1 {
                    reset = true;
                } else {
                    recover = true;
                }
            }
        }
        _ => {}
    }
    if recover {
        let ok = pushed(PATHRECOVER)?;
        o.push = Some((PATHRECOVER, ok));
        if ok {
            // (lane S36: the trim works on the path and the recovery state only -- CAiStamp::Reset comes after it
            // whatever it did: walker 23 at s34-refuseC frame 4135)
            if matches!(a.mode, 3 | 6) {
                o.path_trim = true;
            }
            a.reset(l.clock);
        }
    } else if reset {
        a.reset(l.clock);
    }
    if a.level != 0 && a.c >= k.decay_ticks {
        a.raise(None, 0, dt, l.clock, ak);
    }
    a.c += 1;
    o.after = a;
    Ok(o)
}

#[cfg(test)]
mod callout_tests {
    use super::*;

    /// ai::get_clock_direction's sectors: forward -z, right +x.
    #[test]
    fn clock_hours() {
        assert_eq!(get_clock_direction([0.0, 0.0, -1.0]), 12);
        assert_eq!(get_clock_direction([0.5, 0.0, -0.866]), 1);
        assert_eq!(get_clock_direction([-0.5, 0.0, -0.866]), 11);
        assert_eq!(get_clock_direction([0.966, 0.0, -0.259]), 2);
        assert_eq!(get_clock_direction([0.8, 0.0, -0.6]), 3);
        assert_eq!(get_clock_direction([1.0, 0.0, 0.0]), 4);
        assert_eq!(get_clock_direction([-1.0, 0.0, 0.0]), 8);
        assert_eq!(get_clock_direction([0.5, 0.0, 0.866]), 5);
        assert_eq!(get_clock_direction([0.0, 0.0, 1.0]), 6);
        assert_eq!(get_clock_direction([-0.5, 0.0, 0.866]), 7);
    }

    /// EnemyCallout's sound: held by the player by the speed (800 = 28.3 units/s squared), else the clock + 14, + 12 high.
    #[test]
    fn callout_sound() {
        let mut id = |_: &crate::body::Quat, p: [f32; 3]| Some(p);
        let q = [0.0, 0.0, 0.0, 1.0];
        assert_eq!(enemy_callout_sound(true, [0.0; 3], [30.0, 0.0, 0.0], [0.0; 3], q, &mut id), Some(39));
        assert_eq!(enemy_callout_sound(true, [0.0; 3], [20.0, 0.0, 0.0], [0.0; 3], q, &mut id), Some(62));
        assert_eq!(enemy_callout_sound(false, [0.0, 0.0, -100.0], [0.0; 3], [0.0; 3], q, &mut id), Some(26));
        assert_eq!(enemy_callout_sound(false, [100.0, 0.0, 0.0], [0.0; 3], [0.0; 3], q, &mut id), Some(18));
        assert_eq!(enemy_callout_sound(false, [0.0, 50.0, -100.0], [0.0; 3], [0.0; 3], q, &mut id), Some(38));
    }
}
