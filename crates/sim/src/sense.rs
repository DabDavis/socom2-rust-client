//! Lane S9: the AI's sensing pass, its first layer -- which targets an AI SEAL perceives this frame
//! (CSealCtrl::_GetTargetPerception, OVL2 0x5CC120: a SEAL of another team, awake, within the view
//! range, in the view cone or ahead and fast or -- a Navy SEAL's -- behind and near; a ray then
//! requested of the DI pool) and what CSealCtrlAi::SensorPreTick does to an enemy it does not perceive
//! (the visibility decays by `_visDecay` (-0.15) times itself, its ray dropped, OnSetTargetVisible
//! false).
//!
//! Held to the port's `[ai] <id> T` lines (socom-port lane S9: after CSealCtrlAi::SensorPreTick, the
//! view cone as CSealCtrlAi::UpdateViewCone set it, m_visrange, the SEAL's team, the Navy SEAL bit,
//! and per target its distance, visibility, awareness, flags, ray pending, kind, team, life, neck and
//! ground speed). A perceived target leaves the pass with its ray pending, an unperceived enemy
//! with none: the record's ray flag is the answer.
//!
//! Refused: a turret target (its bits 2 and 0x10 are not traced), a record without the camera's
//! plane (`far`, the word at the host's 0xFC: MW's 0xEC, m_mid_plane). Not written: the ray itself (the DI pool, func_0060AA20's visibility
//! from its hit), the threat (func_0060B7F0), OnSetTargetVisible's reactions, hearing (EventTick).
use crate::record::hexf;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cone {
    pub dot: f32,
    pub vec: [f32; 3],
    pub height: f32,
    pub radius: f32,
    pub point_radius: f32,
    pub inv_height: f32,
    pub pos: [f32; 3],
    pub dir: [f32; 3],
}

impl Cone {
    /// CSensorCone::Contains: the depth along the axis within (0, height], the off-axis distance
    /// within the radius at that depth.
    pub fn contains(&self, p: [f32; 3]) -> (bool, f32) {
        let v = [p[0] - self.pos[0], p[1] - self.pos[1], p[2] - self.pos[2]];
        let dot = self.dir[0] * v[0] + self.dir[1] * v[1] + self.dir[2] * v[2];
        if dot <= 0.0 || dot > self.height {
            return (false, dot);
        }
        let r = self.point_radius + dot * self.inv_height * self.radius;
        (v[2] * v[2] + (v[0] * v[0] + v[1] * v[1]) - dot * dot <= r * r, dot)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub id: u32,
    pub dist_sq: f32,
    pub visibility: f32,
    pub aware: f32,
    pub flags: u32,
    pub ray: bool,
    pub ty: i32,
    pub team: u32,
    pub alive: bool,
    pub neck: [f32; 3],
    pub vel_xz: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Sense {
    pub frame: usize,
    pub id: u32,
    pub cone: Cone,
    pub visrange: f32,
    pub team: u32,
    pub navy: bool,
    /// the camera's plane _GetTargetPerception caps the range by (`far`: records after decomp
    /// 6b6c0d96's trace); None in older records
    pub far: Option<f32>,
    pub targets: Vec<Target>,
}

/// _GetTargetPerception for an AI SEAL (IsPlayer false, IsAi true). `dozing` whether the target is
/// an AI SEAL dozing or asleep. Err for what is refused.
pub fn perceives(s: &Sense, t: &Target, dozing: bool) -> Result<bool, &'static str> {
    if t.team & s.team != 0 {
        return Ok(false);
    }
    if !t.alive {
        return Ok(false);
    }
    match t.ty {
        2 => {}
        3 => return Err("a turret (its bits are not traced)"),
        _ => return Ok(false),
    }
    if dozing {
        return Ok(false);
    }
    let mut range = s.visrange * s.visrange;
    match s.far {
        Some(f) => {
            let far = f * f;
            if far < range {
                range = far;
            }
        }
        None => return Err("the camera's plane (not in the record)"),
    }
    if !(t.dist_sq <= range) {
        return Ok(false);
    }
    let (mut seen, dot) = s.cone.contains(t.neck);
    if !seen {
        if dot > 0.0 {
            if t.vel_xz[0] * t.vel_xz[0] + t.vel_xz[1] * t.vel_xz[1] > 2500.0 {
                seen = true;
            }
        } else if t.dist_sq < 10000.0 && s.navy {
            seen = true;
        }
    }
    Ok(seen)
}

/// An unperceived enemy's fade: (m_aware, m_visibility) after, from the visibility before.
pub fn fade(vis: f32, dt: f32) -> (f32, f32) {
    let rate = -0.15f32 * vis;
    (rate, rate * dt + vis)
}

/// Every `[ai] <id> T` line with the perception's inputs (records after socom-port lane S9's second
/// trace commit: the ` | ` groups).
pub fn senses(log: &str) -> Vec<Sense> {
    let mut v = Vec::new();
    let mut frame = 0usize;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        if t.get(1) != Some(&"T") || t.get(2) != Some(&"cone") {
            continue;
        }
        let p = || -> Option<Sense> {
            // %a prints inf and nan as words (an entity's velW can be inf)
            let f = |i: usize| {
                let x = *t.get(i)?;
                match x.trim_start_matches('-') {
                    "inf" => Some(if x.starts_with('-') { f32::NEG_INFINITY } else { f32::INFINITY }),
                    "nan" => Some(f32::NAN),
                    _ => hexf(x),
                }
            };
            let c = |i: usize| Some([f(i)?, f(i + 1)?, f(i + 2)?]);
            let cone = Cone {
                dot: f(3)?,
                vec: c(4)?,
                height: f(7)?,
                radius: f(8)?,
                point_radius: f(9)?,
                inv_height: f(10)?,
                pos: c(11)?,
                dir: c(14)?,
            };
            let at = |k: &str| t.iter().position(|x| *x == k);
            let vr = at("vr")?;
            let n_at = at("n")?;
            let n: usize = t.get(n_at + 1)?.parse().ok()?;
            let mut k = n_at + 2;
            let mut targets = Vec::with_capacity(n);
            for _ in 0..n {
                if t.get(k + 8) != Some(&"|") {
                    return None;
                }
                targets.push(Target {
                    id: t.get(k)?.parse().ok()?,
                    dist_sq: f(k + 1)?,
                    visibility: f(k + 2)?,
                    aware: f(k + 3)?,
                    flags: u32::from_str_radix(t.get(k + 4)?, 16).ok()?,
                    ray: t.get(k + 7)? == &"1",
                    ty: t.get(k + 9)?.parse().ok()?,
                    team: u32::from_str_radix(t.get(k + 10)?, 16).ok()?,
                    alive: t.get(k + 11)? == &"1",
                    neck: c(k + 12)?,
                    vel_xz: [f(k + 15)?, f(k + 16)?],
                });
                k += 17;
            }
            Some(Sense {
                frame,
                id: t.first()?.parse().ok()?,
                cone,
                visrange: f(vr + 1)?,
                team: u32::from_str_radix(t.get(at("tm")? + 1)?, 16).ok()?,
                navy: t.get(at("ns")? + 1)? == &"1",
                far: at("far").and_then(|i| f(i + 1)),
                targets,
            })
        };
        if let Some(s) = p() {
            v.push(s);
        }
    }
    v
}

/// Lane sense3: `CSealCtrlAi::UpdateViewCone` (OVL2 0x5C9400): the point GetHeadParams' (the head's place in the
/// world: [`crate::dipool::part_w`] of "head"), the direction halfway between the head's look in the world (the node's
/// rotation of `m_look.m_curr_dir`: [`crate::throw::rotate`]) and the body's back (the node matrix's third row
/// negated) -- not normalised --, the height the view range (`m_visrange.Get()`), the radius the field of view's
/// tangent times it, the point radius 25. `dot` and `vec` are Contains' scratch (left as they were: 0 here).
pub fn view_cone_ai(head: [f32; 3], look_w: [f32; 3], m: &[f32; 16], visrange: f32, fovtan: f32) -> Cone {
    let back = [-m[8], -m[9], -m[10]];
    let d = [(look_w[0] + back[0]) * 0.5, (look_w[1] + back[1]) * 0.5, (look_w[2] + back[2]) * 0.5];
    let height = 1.0 * visrange;
    Cone { dot: 0.0, vec: [0.0; 3], height, radius: fovtan * visrange, point_radius: 25.0, inv_height: 1.0 / height, pos: head, dir: d }
}
