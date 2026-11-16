//! The AI SEALs' controller (lane S5): `CSealCtrlAi`'s frame -- what turns an AI SEAL's brain into
//! the throttles its body reads, the way the pad drives the player's -- written from the decomp
//! (`gamez/zseal/seal_ai.cpp`, `ai/seal_aifollow.cpp`) and held to the port's `[ai]` record
//! (socom-port `PLAT_AI_TRACE=1 SIM=2 tools/sim_record.sh`; `PLAT_RAND_TRACE=1` adds the draws).
//!
//! The record, per awake AI SEAL and frame: `[ai] <id> p ...` (the controller on PreTick's entry),
//! `[ai] <id> g ...` (on its return), and the player's five phase lines as `[ai] <id> a..e`.
//!
//! Written:
//! - [`approach`]: the throttles run toward the goals the brain asked (`func_0056C550`, the end of
//!   `CSealCtrlAi::PreTick`: `ApproachThrottle` per axis at the mode's rate, the look's scale);
//! - [`creep`]: `CSealCtrl::CreepTick` (OVL2 0x566DC0) -- the goal point's critically damped pull
//!   along and across, the goal direction's turn (`CSealCtrlAi::ComputeTurnThrottle`: the alert
//!   band's and the look's slowing) -- the throttle goals;
//! - [`Lcg`]: newlib's rand (the port's, since socom-port c6a59a9; the game's one source of
//!   nondeterminism) and the RTC's seed;
//! - [`seal_record`]: an AI SEAL's phase lines as a [`crate::record::Record`], so the body's replay
//!   (`crate::mreplay`) runs on it unchanged -- with the record's `thr` or this side's.
//!
//! Not written (refused where a frame needs them): the brain above the throttles' goals -- the AI
//! state stack's ticks (`StateTick`), the follow state (`CAiSFollow::Tick`), the path planner (A*
//! over AIMAPS.MPS), `PathFollowTick`'s line walk and actions, the AI map's line walk in
//! `CSealCtrlAi::CreepTick`, the perception (`SensorPreTick`), the events.

use crate::record::{Record, hexf};

/// The AI's tunings (OVL2 data, r0001): the throttle ramp's and the creep's.
#[derive(Clone, Debug)]
pub struct Consts {
    /// data_006500A0: the ramp's factor by AI mode (`m_3f4`)
    pub mode_k: [f32; 9],
    /// data_0064FFB0 / 0064FFC0: each axis's rate rising (the goal the larger) and falling
    pub up: [f32; 3],
    pub down: [f32; 3],
    /// data_0064FFD0: close enough to snap
    pub eps: f32,
    /// data_006500D0: the goals' scale; data_006500E0: the walk's two at look mode 9
    pub scale: [f32; 4],
    pub look9: f32,
    /// data_00650128..34: the creep's pulls -- across (k, damping), along (k, damping)
    pub across_k: f32,
    pub across_d: f32,
    pub along_k: f32,
    pub along_d: f32,
    /// data_0064FDA0: the side throttle's cap
    pub side_max: f32,
    /// data_006501D8: nearer than this the goal point is not yet "arrived" for the turn
    pub near: f32,
    /// data_006501E0 / 006501E8: the turn's goal and its tolerance (the direction dropped)
    pub dir_goal: f32,
    pub dir_eps: f32,
    /// data_0064FD98: the AI's turn rate
    pub turn_max: f32,
    /// data_0065C700: the alert bands' ceilings
    pub bands: [f32; 5],
}

fn f32s<const N: usize>(o: &overlay::Overlay, va: u32) -> Option<[f32; N]> {
    let b = o.at(va, 4 * N)?;
    let mut r = [0.0; N];
    for (i, c) in b.chunks_exact(4).enumerate() {
        r[i] = f32::from_le_bytes(c.try_into().ok()?);
    }
    Some(r)
}

impl Consts {
    /// From OVL2 (`ZSealEtc.bin`, r0001).
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let one = |va| f32s::<1>(zsealetc, va).map(|v| v[0]);
        let c = f32s::<4>(zsealetc, 0x0065_0128)?;
        Some(Consts {
            mode_k: f32s(zsealetc, 0x0065_00A0)?,
            up: f32s(zsealetc, 0x0064_FFB0)?,
            down: f32s(zsealetc, 0x0064_FFC0)?,
            eps: one(0x0064_FFD0)?,
            scale: f32s(zsealetc, 0x0065_00D0)?,
            look9: one(0x0065_00E0)?,
            across_k: c[0],
            across_d: c[1],
            along_k: c[2],
            along_d: c[3],
            side_max: one(0x0064_FDA0)?,
            near: one(0x0065_01D8)?,
            dir_goal: one(0x0065_01E0)?,
            dir_eps: one(0x0065_01E8)?,
            turn_max: one(0x0064_FD98)?,
            bands: f32s(zsealetc, 0x0065_C700)?,
        })
    }
}

/// `_close_enough<f>`: `d >= -eps && d <= eps`.
fn close(a: f32, b: f32, eps: f32) -> bool {
    let d = a - b;
    d >= -eps && d <= eps
}

fn saturate(v: f32, lo: f32, hi: f32) -> f32 {
    if v > hi {
        hi
    } else if v < lo {
        lo
    } else {
        v
    }
}

/// One axis's `ApproachThrottle` (func_0056C550's inline): the throttle moved toward its goal by the
/// axis's rate -- rising when the goal is the larger in size -- times the mode's factor and the
/// frame's time, never past it; at once with no rate; snapped once close enough.
pub fn approach_axis(c: &Consts, mode: u8, axis: usize, cur: f32, goal: f32, dt: f32) -> f32 {
    let d = goal - cur;
    if d == 0.0 {
        return cur;
    }
    let k = c.mode_k[mode as usize];
    let rate = if goal.abs() >= cur.abs() { c.up[axis] } else { c.down[axis] };
    if rate <= 0.0 {
        return goal;
    }
    let sign = if d >= 0.0 { 1.0 } else { -1.0 };
    let mut step = dt * (rate * k) * sign;
    step = if step.abs() <= d.abs() { step } else { d };
    let t = cur + step;
    if close(t, goal, c.eps) { goal } else { t }
}

/// What func_0056C550 reads besides the throttles.
#[derive(Clone, Debug, Default)]
pub struct ApproachIn {
    pub mode: u8,
    /// the AI state's kind (`GetJumpFlag`: 9 the follow)
    pub state: i32,
    pub look_mode: i32,
    /// the controller's `m_throttle[0..3]` as the brain left them
    pub thr: [f32; 4],
    /// `m_throttle_goal[0..2]` and the fourth throttle (`m_260`, copied)
    pub goal: [f32; 3],
    pub thr3: f32,
}

/// func_0056C550 (OVL2): the AI's throttles run toward the goals it asked. Refused: an AI anim
/// holding them (func_005712F0), a leaning SEAL (state 4), the creep's stamp (bit 0 of m_stamp.m_8),
/// a restrained prone SEAL (not traced).
pub fn approach(c: &Consts, i: &ApproachIn, dt: f32) -> [f32; 4] {
    let mut scale = c.scale;
    if i.state != 9 && i.look_mode == 9 {
        scale[0] = c.look9;
        scale[1] = c.look9;
    }
    let x = approach_axis(c, i.mode, 0, i.thr[0], i.goal[0] * scale[0], dt);
    let y = approach_axis(c, i.mode, 1, i.thr[1], i.goal[1] * scale[1], dt);
    let z = approach_axis(c, i.mode, 2, i.thr[2], i.goal[2] * scale[2], dt);
    [x, y, z, i.thr3]
}

/// What `CSealCtrl::CreepTick` reads.
#[derive(Clone, Debug, Default)]
pub struct CreepIn {
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub goal_pos: [f32; 3],
    pub goal_dir: [f32; 3],
    pub tolerance: f32,
    pub speed: f32,
    /// the SEAL's place (`m_posW`) and its node's facing (`-m_matrix[2]` x and z)
    pub pos: [f32; 3],
    pub face: [f32; 2],
    /// `m_throttle[0]`, `[1]`
    pub thr: [f32; 2],
    /// asked to walk at the goal point
    pub walk: bool,
    /// the AI's mode (7 turns while walking)
    pub mode: u8,
    /// what CSealCtrlAi::ComputeTurnThrottle reads: the alertness (m_aware's value), the look mode
    pub alert: f32,
    pub look_mode: i32,
    pub navy_seal: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreepOut {
    /// the three throttle goals set (none when there was no goal)
    pub goal: Option<[f32; 3]>,
    pub pos_valid: bool,
    pub dir_valid: bool,
}

/// `CVector::Normalize` on (x, 0, z) (the game's: 1/sqrt times each).
fn normalize_xz(x: f32, z: f32) -> (f32, f32) {
    let l = (x * x + 0.0 * 0.0 + z * z).sqrt();
    if l == 0.0 {
        return (x, z);
    }
    let inv = 1.0 / l;
    (x * inv, z * inv)
}

/// The free `ComputeTurnThrottle` (seal_ai.cpp's inline): none past the dead zone, the cross product
/// times 1.25 within 20 degrees (held to `max`), the whole rate by its sign beyond. Returns the turn
/// and the dot product.
pub fn turn_throttle(dir: [f32; 2], goal: [f32; 3], max: f32) -> (f32, f32) {
    let dot = dir[0] * goal[0] + dir[1] * goal[2];
    let cross = dir[1] * goal[0] - dir[0] * goal[2];
    let turn = if dot > 1.0 {
        0.0
    } else if dot > 0.939_689_99_f32 {
        saturate(cross * 1.25, -max, max)
    } else {
        max * if cross >= 0.0 { 1.0 } else { -1.0 }
    };
    (turn, dot)
}

/// `CSealCtrlAi::ComputeTurnThrottle` (OVL2, slot 0x9C): the AI's rate, slowed by its speed in the
/// two lowest alert bands or at look mode 9 -- not for a Navy SEAL in mode 6.
pub fn ai_turn_throttle(c: &Consts, i: &CreepIn, dir: [f32; 2]) -> (f32, f32) {
    let mut max = c.turn_max;
    if !(i.mode == 6 && i.navy_seal) {
        let band = (0..5).find(|&b| i.alert < c.bands[b]).unwrap_or(4);
        let slow = band <= 1 || i.look_mode == 9;
        if slow {
            max *= 0.35 * (1.0 - i.speed) + 1.0 * i.speed;
        }
    }
    turn_throttle(dir, i.goal_dir, max)
}

/// `CSealCtrl::CreepTick` past its goal timer (OVL2 0x566DC0): the goal point's pulls and the goal
/// direction's turn, the three throttle goals set. `dt` is the frame's (data_0066B0F8, PreTick's).
pub fn creep(c: &Consts, i: &CreepIn, dt: f32) -> CreepOut {
    let mut o = CreepOut {
        goal: None,
        pos_valid: i.pos_valid,
        dir_valid: i.dir_valid,
    };
    if !(i.pos_valid || i.dir_valid) {
        return o;
    }
    let (fx, fz) = normalize_xz(i.face[0], i.face[1]);
    let (rx, rz) = (-fz, fx);
    let mut t = [0.0f32; 3];
    let mut arrived = true;
    if i.pos_valid && i.walk {
        let mut dx = i.goal_pos[0] - i.pos[0];
        let mut dz = i.goal_pos[2] - i.pos[2];
        let dist = (dx * dx + dz * dz).sqrt();
        if dist != 0.0 {
            let inv = 1.0 / dist;
            dx *= inv;
            dz *= inv;
        }
        // DotP: a.x*b.x + a.y*b.y + a.z*b.z, the y terms zero
        let along = fx * dx + 0.0 * 0.0 + fz * dz;
        let across = rx * dx + 0.0 * 0.0 + rz * dz;
        if dist < c.near {
            arrived = false;
        }
        let vx = i.thr[0];
        let mut x = c.along_k * 0.0 - (c.along_k * (-dist * along) + c.along_d * vx);
        x *= dt;
        x += vx;
        t[0] = saturate(x, -i.speed, i.speed);
        let vz = i.thr[1];
        let top = if i.speed < c.side_max { i.speed } else { c.side_max };
        let mut z = c.across_k * 0.0 - (c.across_k * (-dist * across) + c.across_d * vz);
        z *= dt;
        z += vz;
        t[1] = saturate(z, -top, top);
        if dist <= i.tolerance {
            o.pos_valid = false;
            arrived = true;
        }
    }
    let turn = !o.pos_valid || arrived || i.mode == 7;
    if i.dir_valid && turn {
        let (tt, _) = ai_turn_throttle(c, i, [fx, fz]);
        t[2] = tt;
        if close(t[2], c.dir_goal, c.dir_eps) {
            o.dir_valid = false;
        }
    }
    o.goal = Some(t);
    o
}

/// newlib's rand (stdlib/rand.c): the 64-bit LCG, Knuth's multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lcg(pub u64);

impl Lcg {
    pub fn srand(seed: u32) -> Lcg {
        Lcg(seed as u64)
    }
    pub fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 32) & 0x7fff_ffff) as i32
    }
    /// zsys_init.cpp's seed from the RTC (`sceCdReadClock`'s BCD fields, as read):
    /// srand(year + month + day + hour * 100 + minute * 10000 + second), then srand(rand()).
    pub fn from_rtc(bcd: [u8; 6]) -> (u32, Lcg) {
        let [ss, mm, hh, dd, mo, yy] = bcd.map(|b| b as u32);
        let seed = yy + mo + dd + hh * 100 + mm * 10000 + ss;
        let mut g = Lcg::srand(seed);
        let r = g.rand() as u32;
        (seed, Lcg::srand(r))
    }
    /// The RTC's BCD fields (second, minute, hour, day, month, year) of a Unix time, UTC -- the
    /// port's PLAT_CLOCK.
    pub fn bcd_of_unix(t: u64) -> [u8; 6] {
        let days = (t / 86400) as i64;
        let s = t % 86400;
        // civil from days (Howard Hinnant's algorithm)
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (if m <= 2 { y + 1 } else { y }) as u32;
        let bcd = |v: u32| ((v / 10) << 4 | (v % 10)) as u8;
        [
            bcd((s % 60) as u32),
            bcd((s / 60 % 60) as u32),
            bcd((s / 3600) as u32),
            bcd(d),
            bcd(m),
            bcd(y % 100),
        ]
    }
}

/// The controller's state as an `[ai] <id> p|g` line prints it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub mode: u8,
    pub mode_prev: u8,
    pub state: i32,
    pub bits: u32,
    pub thg: [f32; 4],
    pub goal_type: i32,
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub goal_pos: [f32; 3],
    pub goal_dir: [f32; 3],
    pub tolerance: f32,
    pub speed: f32,
    pub stance: i32,
    pub stance_asked: i32,
    pub look_mode: i32,
    pub aware: [f32; 2],
    /// the path's points and its last two (loc word, width, flags), the last first
    pub path_len: usize,
    pub path_tail: Vec<(u32, u8, u8)>,
    pub leg_from: [f32; 3],
    pub leg_to: [f32; 3],
    pub leg_dot: f32,
    pub leg_done: f32,
    pub path_tolerance: f32,
    pub strafe_time: f32,
    pub strafe: f32,
    pub here: u32,
    pub face: [f32; 2],
    pub thr: [f32; 4],
    pub stamp: u32,
    pub ss: u32,
}

fn group(t: &[&str]) -> Option<Group> {
    let at = |k: &str| t.iter().position(|x| *x == k).map(|i| &t[i + 1..]);
    let fs = |s: &[&str], n: usize| -> Option<Vec<f32>> { (0..n).map(|i| hexf(s.get(i)?)).collect() };
    let int = |s: &str| s.parse::<i64>().ok();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let m = at("mode")?;
    let gl = at("gl")?;
    let stn = at("stn")?;
    let path = at("path")?;
    let path_len = int(path.first()?)? as usize;
    let mut path_tail = Vec::new();
    for k in 0..path_len.min(2) {
        let b = 1 + 3 * k;
        path_tail.push((hex(path.get(b)?)?, int(path.get(b + 1)?)? as u8, int(path.get(b + 2)?)? as u8));
    }
    let leg = fs(at("leg")?, 11)?;
    let face = fs(at("face")?, 2)?;
    let thr = fs(at("thr")?, 4)?;
    let thg = fs(at("thg")?, 4)?;
    let glf = fs(&gl[3..], 8)?;
    let aw = fs(at("aw")?, 2)?;
    Some(Group {
        mode: int(m.first()?)? as u8,
        mode_prev: int(m.get(1)?)? as u8,
        state: int(at("as")?.first()?)? as i32,
        bits: hex(at("bits")?.first()?)?,
        thg: [thg[0], thg[1], thg[2], thg[3]],
        goal_type: int(gl.first()?)? as i32,
        pos_valid: gl.get(1)? == &"1",
        dir_valid: gl.get(2)? == &"1",
        goal_pos: [glf[0], glf[1], glf[2]],
        goal_dir: [glf[3], glf[4], glf[5]],
        tolerance: glf[6],
        speed: glf[7],
        stance: int(stn.first()?)? as i32,
        stance_asked: int(stn.get(1)?)? as i32,
        look_mode: int(at("look")?.first()?)? as i32,
        aware: [aw[0], aw[1]],
        path_len,
        path_tail,
        leg_from: [leg[0], leg[1], leg[2]],
        leg_to: [leg[3], leg[4], leg[5]],
        leg_dot: leg[6],
        leg_done: leg[7],
        path_tolerance: leg[8],
        strafe_time: leg[9],
        strafe: leg[10],
        here: hex(at("here")?.first()?)?,
        face: [face[0], face[1]],
        thr: [thr[0], thr[1], thr[2], thr[3]],
        stamp: hex(at("stamp")?.first()?)?,
        ss: hex(at("ss")?.first()?)?,
    })
}

/// One AI SEAL's controller on one frame.
#[derive(Clone, Debug, Default)]
pub struct SealFrame {
    pub p: Option<Group>,
    pub g: Option<Group>,
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub n: usize,
    pub dt: f32,
    pub seals: std::collections::BTreeMap<u32, SealFrame>,
    /// the frame's rand draws: (caller, value)
    pub rand: Vec<(u32, i32)>,
}

/// The `[ai]` and `[rand]` lines of a record.
#[derive(Clone, Debug, Default)]
pub struct AiRecord {
    pub seeds: Vec<u32>,
    /// draws before the first mission frame
    pub rand_before: Vec<(u32, i32)>,
    pub frames: Vec<Frame>,
}

pub fn parse(log: &str) -> AiRecord {
    let mut r = AiRecord::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            r.frames.push(Frame {
                n: t.first().and_then(|x| x.parse().ok()).unwrap_or(r.frames.len()),
                dt: t.get(2).and_then(|x| hexf(x)).unwrap_or(f32::NAN),
                ..Frame::default()
            });
        } else if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse().ok()) {
                    r.seeds.push(s);
                }
            } else if let (Some(c), Some(v)) = (
                t.first().and_then(|x| u32::from_str_radix(x, 16).ok()),
                t.get(1).and_then(|x| x.parse().ok()),
            ) {
                match r.frames.last_mut() {
                    Some(f) => f.rand.push((c, v)),
                    None => r.rand_before.push((c, v)),
                }
            }
        } else if let Some(rest) = line.strip_prefix("[ai] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
                continue;
            };
            let Some(f) = r.frames.last_mut() else { continue };
            let sf = f.seals.entry(id).or_default();
            match *kind {
                "p" => sf.p = group(&t[2..]),
                "g" => sf.g = group(&t[2..]),
                _ => {}
            }
        }
    }
    r
}

/// An AI SEAL's phase lines as a [`Record`]: its `[ai] <id> a..e` lines read as the player's
/// `[sim] a..e`, under the record's own frame lines -- the body's replay (`crate::mreplay`) runs on
/// it as on the player's. No pad, layout or `[di]` lines (the grid's queries are not told apart by
/// SEAL in the record).
pub fn seal_record(log: &str, id: u32) -> Record {
    let pre = format!("[ai] {id} ");
    let mut s = String::with_capacity(log.len() / 8);
    for line in log.lines() {
        if line.starts_with("[sim] F ") {
            s.push_str(line);
            s.push('\n');
        } else if let Some(rest) = line.strip_prefix(&pre)
            && matches!(rest.as_bytes().first(), Some(b'a'..=b'e'))
            && rest.as_bytes().get(1) == Some(&b' ')
        {
            s.push_str("[sim] ");
            s.push_str(rest);
            s.push('\n');
        }
    }
    crate::record::parse(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtc_seed() {
        // PLAT_CLOCK 1068508800: 2003-11-11 00:00:00 UTC -> 03 + 11 + 11 = 37 in BCD
        let bcd = Lcg::bcd_of_unix(1_068_508_800);
        assert_eq!(bcd, [0, 0, 0, 0x11, 0x11, 0x03]);
        let (seed, g) = Lcg::from_rtc(bcd);
        assert_eq!(seed, 37);
        assert_eq!(g, Lcg(1_138_248_332));
    }

    #[test]
    fn turn() {
        // straight ahead: no turn; behind: the whole rate by the cross product's sign
        assert_eq!(turn_throttle([0.0, 1.0], [0.0, 0.0, 1.0], 2.0).0, 0.0);
        assert_eq!(turn_throttle([0.0, 1.0], [1.0, 0.0, -0.1], 2.0).0, 2.0);
        assert_eq!(turn_throttle([0.0, 1.0], [-1.0, 0.0, -0.1], 2.0).0, -2.0);
    }
}

/// One AI SEAL's controller held to the record (see [`replay`]).
#[derive(Clone, Debug, Default)]
pub struct SealReport {
    /// frames with both the entry and the return lines
    pub frames: usize,
    /// func_0056C550 from the brain's goals (the `g` line's `thg`) and the entry's throttles,
    /// against the return's `m_throttle`
    pub ramp_same: usize,
    pub ramp_first_diff: Option<(usize, String)>,
    /// frames the ramp's refusals held (the creep's stamp, bit 0 of m_stamp.m_8)
    pub ramp_refused: usize,
    /// frames by mode (`m_3f4` on return)
    pub modes: std::collections::BTreeMap<u8, usize>,
    /// CreepTick's goals (mode 6 with the follow creeping, modes 2 and 4) against the `g` line's
    /// `thg` and goal bits
    pub creep_same: usize,
    pub creep_frames: usize,
    pub creep_first_diff: Option<(usize, String)>,
}

fn bits4(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// The controller's frame for each AI SEAL in `ids` (every one when empty), held to the record:
/// the ramp on every frame, the creep where the brain creeps.
pub fn replay(rec: &AiRecord, c: &Consts, ids: &[u32]) -> std::collections::BTreeMap<u32, SealReport> {
    let mut out: std::collections::BTreeMap<u32, SealReport> = Default::default();
    for f in &rec.frames {
        for (&id, sf) in &f.seals {
            if !ids.is_empty() && !ids.contains(&id) {
                continue;
            }
            let (Some(p), Some(g)) = (&sf.p, &sf.g) else { continue };
            let r = out.entry(id).or_default();
            r.frames += 1;
            *r.modes.entry(g.mode).or_default() += 1;
            // the ramp
            if g.stamp & 1 != 0 {
                r.ramp_refused += 1;
            } else {
                let i = ApproachIn {
                    mode: g.mode,
                    state: g.state,
                    look_mode: g.look_mode,
                    thr: p.thr,
                    goal: [g.thg[0], g.thg[1], g.thg[2]],
                    thr3: g.thr[3],
                };
                let t = approach(c, &i, f.dt);
                if bits4(&t) == bits4(&g.thr) {
                    r.ramp_same += 1;
                } else if r.ramp_first_diff.is_none() {
                    r.ramp_first_diff = Some((
                        f.n,
                        format!(
                            "mode {} from {:?} to goals {:?}: ours {:?}, the port's {:?}",
                            g.mode, p.thr, g.thg, t, g.thr
                        ),
                    ));
                }
            }
            // the creep: the follow's (mode 6) and the plain creeps' (2, 4) -- with the goal point
            // walked only where the AI map's line walk would not drop it (not modelled: refused when
            // the return lost the point short of its tolerance)
            if matches!(g.mode, 2 | 4 | 6) && p.mode == g.mode {
                let i = CreepIn {
                    pos_valid: p.pos_valid,
                    dir_valid: p.dir_valid,
                    goal_pos: p.goal_pos,
                    goal_dir: p.goal_dir,
                    tolerance: p.tolerance,
                    speed: p.speed,
                    pos: [0.0; 3],
                    face: p.face,
                    thr: [p.thr[0], p.thr[1]],
                    walk: false,
                    mode: p.mode,
                    alert: p.aware[0],
                    look_mode: p.look_mode,
                    navy_seal: p.bits & 2 != 0,
                };
                if p.pos_valid {
                    // the goal point needs the SEAL's place and the line walk: not taken yet
                    continue;
                }
                let o = creep(c, &i, f.dt);
                r.creep_frames += 1;
                let want = if p.pos_valid || p.dir_valid {
                    Some([g.thg[0], g.thg[1], g.thg[2]])
                } else {
                    None
                };
                let same = o.goal.map(|t| bits4(&t)) == want.map(|t| bits4(&t)) && o.dir_valid == g.dir_valid;
                if same || (o.goal.is_none() && g.thg[..3].iter().all(|x| *x == 0.0)) {
                    r.creep_same += 1;
                } else if r.creep_first_diff.is_none() {
                    r.creep_first_diff = Some((f.n, format!("{i:?} -> {o:?}; the port's thg {:?} dir_valid {}", g.thg, g.dir_valid)));
                }
            }
        }
    }
    out
}
