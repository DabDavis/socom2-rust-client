//! The camera's shot check (lane S20), written from the decomp's `zseal/seal_env.cpp`:
//! `CZSealBody::CheckDIShoot(from, mat)` (OVL2 0x5AA6E0) with its inlines ShootThrough,
//! IntersectsPast, Near and ClearHit, and the blocked-reticle probe func_005B6240 -- the ray from the
//! camera's eye along its -z out to the weapon's range (at least 600, at most the camera's
//! `m_mid_plane`), the world's hits along it (`crate::collide`, the camera's collision flag on), the
//! nearest one a shot stops at handed to SetAimPointW (else the ray's end); then, the weapon up,
//! the probe from the aim point to the aim and, when it meets something short of the reticle's
//! hit, the aim kept at what blocks it (`SetAimPointW(.., true)`, `m_retblocked`).
//!
//! What it reads besides the world: the camera's eye and matrix and far plane (the camera is not
//! modelled: the record's `Ac` line), the network flag, the auto-aim option and the kit's reticle
//! type (the same line), the current weapon's `GetMaxRange()`, the weapon-up's linear weight and
//! `m_weapon_state`, the body's place and the aim (`crate::aim`).
//!
//! The aim's assist (func_005AB1C0, [`assist`]) answers the caller's closure: a target's point after PerturbAim
//! ([`perturb_aim`]: its two draws on the mission's stream) is the aim (`SetAimPointW(point, 0, false)`, the camera's
//! hit dropped, `m_autoaimed`). Refused: GetAP without `m_curr_aimpt` (GetFirepointPos by name), a
//! turret's probe (`m_eb8`). Not kept: the reticle's action hit (`m_last_reticule_action`: no aim
//! call reads it), the blocked reticle's place on the screen (the HUD's).

use crate::aim::{Aim, Body, Limits};
use crate::collide::{Collide, Hit, Set};
use crate::material::Materials;

type R<T> = Result<T, &'static str>;
type P = [f32; 3];

thread_local! {
    static CONTROL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The tests' negative controls: 1 every hit stops a shot (ShootThrough left out); 2 the range not
/// held to the camera's far plane; 3 the blocked-reticle probe left out; 0 none.
pub fn set_control(k: u8) {
    CONTROL.with(|c| c.set(k));
}

/// What CheckDIShoot reads that is not the world's or the aim's.
#[derive(Clone, Copy, Debug)]
pub struct ShootIn {
    /// The camera's eye and matrix (`from`, `mat`), its `m_mid_plane`.
    pub from: P,
    pub mat: [f32; 16],
    pub mid_plane: f32,
    /// `theNetwork + 1` (online), `_AutoAim`, `GetCurReticule()`.
    pub net: bool,
    pub auto_aim: bool,
    pub reticule: i32,
    /// The current item (`m_kit.GetCurItem()`): its id and `GetMaxRange()`; none, 0.
    pub item: Option<u8>,
    pub max_range: f32,
    /// `m_weapon_state` (GetWeaponState() is it without bit 4), `m_eb8` set.
    pub weapon_state: u32,
    pub eb8: bool,
}

/// A SetAimPointW the check made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    pub pt: Option<P>,
    pub norm: Option<P>,
    pub keep: bool,
}

/// What the check did.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub to: P,
    /// The camera ray's hits in the walk's order, and the one kept (`m_last_reticule`).
    pub hits: Vec<Hit>,
    pub last: Option<Hit>,
    pub calls: Vec<Call>,
    /// The aim after each call.
    pub aims: Vec<Aim>,
    /// Whether the assist was asked (func_005AB1C0).
    pub assist_asked: bool,
    /// The probe's ends and hit, when it ran.
    pub probe: Option<(P, P, Option<Hit>)>,
}

/// `ShootThrough(is)`: a hit a shot stops at -- a material known, not under a polygon of camera
/// type 1, neither volumetric nor liquid, and passing under 0.98 of a shot unless a pickup's.
pub fn shoot_through(h: &Hit, mats: &Materials) -> bool {
    if CONTROL.with(|c| c.get()) == 1 {
        return true;
    }
    // GetMaterial: the polygon's, 0 the default (the list's first is the default's copy);
    // MaterialEx past the table the first
    let i = h.material() as usize;
    let m = mats.list.get(i).unwrap_or(&mats.list[0]);
    if (h.flags >> 18) & 3 == 1 {
        return false;
    }
    !(m.volumetric || m.liquid || m.penetration >= 0.98 && !m.pickup)
}

fn dist2(p: P, from: P) -> f32 {
    // is->m_pos.Sub(from, &v); v.x * v.x + v.y * v.y + v.z * v.z
    let v = [p[0] - from[0], p[1] - from[1], p[2] - from[2]];
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

/// `Near(a, x, y, z)`: each within 0.008.
fn near(a: P, s: P) -> bool {
    (a[0] - s[0]).abs() <= 0.008 && (a[1] - s[1]).abs() <= 0.008 && (a[2] - s[2]).abs() <= 0.008
}

/// A ray the world is asked (`CWorld::GetIntersects`: CGrid::GetIntersect's set, the record's
/// `[di] I` form -- the first word 0x50000, 256 hits at most, every region).
fn ray(col: &mut Collide, vu0: &mut crate::body::Vu0, from: P, to: P, camera: bool) -> R<Vec<Hit>> {
    let mut s = Set { word0: 0x50000, tail: from, tip: to, buf: 256, mask: 0xFFFF_FFFF, ignore: None, hits: vec![] };
    col.camera_flag = camera;
    col.intersect(vu0, &mut s, std::ptr::null());
    col.camera_flag = false;
    if col.refused.is_some() {
        return Err("the reticle's ray refused by the world's collision (crate::collide)");
    }
    Ok(s.hits)
}

/// `func_005B6240(seal, from, to)`: the nearest hit a shot stops at (the first taken, then only a
/// nearer one), none else.
fn probe(col: &mut Collide, vu0: &mut crate::body::Vu0, mats: &Materials, from: P, to: P) -> R<Option<Hit>> {
    let hits = ray(col, vu0, from, to, false)?;
    let mut best = 0.0f32;
    let mut hit: Option<Hit> = None;
    for h in hits {
        if shoot_through(&h, mats) {
            let d = dist2(h.pos, from);
            if hit.is_none() || d < best {
                best = d;
                hit = Some(h);
            }
        }
    }
    Ok(hit)
}

/// The check's state across frames: the kit's `m_retblocked`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shoot {
    pub blocked: bool,
    pub autoaimed: bool,
}

impl Shoot {
    /// `CheckDIShoot(from, mat)` for the player (an AI's or a remote SEAL's returns at once: not
    /// asked here). `assist` answers func_005AB1C0 when asked (given the camera's hit, its `from`): the target's point
    /// after PerturbAim (its draws taken), or none.
    /// `linear_weight` is `m_wep_seq.LinearWeight()` (the caller's: it clamps the sequence's time;
    /// always reached past the aim calls).
    #[allow(clippy::too_many_arguments)]
    pub fn check_di_shoot(
        &mut self,
        col: &mut Collide,
        vu0: &mut crate::body::Vu0,
        mats: &Materials,
        aim: &mut Aim,
        lim: &Limits,
        body: &Body,
        i: &ShootIn,
        linear_weight: f32,
        assist: &mut dyn FnMut(Option<P>) -> R<Option<P>>,
    ) -> R<Out> {
        let mut out = Out::default();
        let mut range = 600.0f32;
        let r = if i.item.is_some() { i.max_range } else { 0.0 };
        if r > 600.0 {
            range = r;
        }
        if range > i.mid_plane && CONTROL.with(|c| c.get()) != 2 {
            range = i.mid_plane;
        }
        let to = pkt::vu0::transform3(&i.mat, &[0.0, 0.0, -range]);
        out.to = to;
        let hits = ray(col, vu0, i.from, to, true)?;
        let mut best = (range + 1.0) * (range + 1.0);
        let mut hit: Option<&Hit> = None;
        for h in &hits {
            if shoot_through(h, mats) {
                let d = dist2(h.pos, i.from);
                if hit.is_none() || d < best {
                    hit = Some(h);
                    best = d;
                }
            }
            // (the action's hit -- ActionOf the hit's node -- is m_last_reticule_action's: not kept)
        }
        let mut hit = hit.cloned();
        let mut aimed = false;
        let mut s = [0f32; 3];
        let mut autoaimed = false;
        let mut call = |aim: &mut Aim, out: &mut Out, pt: Option<P>, norm: Option<P>, keep: bool| -> R<()> {
            out.calls.push(Call { pt, norm, keep });
            aim.set_aim_point_w(vu0, lim, body, pt, norm, keep)?;
            out.aims.push(*aim);
            Ok(())
        };
        if !i.net && !self.blocked && i.auto_aim && i.reticule != 4 {
            out.assist_asked = true;
            // (lane n49) a target held (0x200) in the assist's circle: PerturbAim's point the aim (SetAimPointW(aim, 0,
            // false)), the camera's hit dropped -- m_last_reticule kept as the last check left it (not modelled: no aim
            // call reads it), the kit's m_aimpt the point (no reader past the HUD's)
            // func_005AB1C0's `from` is `&hit->m_pos`: m_pos at 0, so null with no hit (the weapon's range then)
            if let Some(pt) = assist(hit.as_ref().map(|h| h.pos))? {
                call(aim, &mut out, Some(pt), None, false)?;
                aimed = true;
                s = pt;
                hit = None;
                autoaimed = true;
            }
        }
        self.autoaimed = autoaimed;
        if let Some(h) = &hit {
            call(aim, &mut out, Some(h.pos), Some(h.norm), false)?;
            aimed = true;
            s = h.pos;
        } else if !aimed {
            call(aim, &mut out, Some(to), None, false)?;
        }
        out.last = hit;
        out.hits = hits;
        if linear_weight == 0.0 {
            self.blocked = false;
            return Ok(out);
        }
        // GetAP: m_curr_aimpos + m_posW
        if !aim.aimpt {
            return Err("the blocked-reticle probe's GetAP without m_curr_aimpt (GetFirepointPos by name): not written");
        }
        let ap = [aim.aimpos[0] + body.pos_w[0], aim.aimpos[1] + body.pos_w[1], aim.aimpos[2] + body.pos_w[2]];
        let tgt = aim.point;
        if i.eb8 {
            return Err("a turret's blocked-reticle probe (m_eb8's Virtual60): not written");
        }
        if CONTROL.with(|c| c.get()) == 3 {
            self.blocked = false;
            return Ok(out);
        }
        let block = probe(col, vu0, mats, ap, tgt)?;
        out.probe = Some((ap, tgt, block.clone()));
        let ws = i.weapon_state;
        match block {
            Some(b)
                if !autoaimed
                    && i.item.is_some_and(|id| id != 190)
                    && ((ws & !0x10) == 1 || ws == 18)
                    && !(aimed && near(b.pos, s)) =>
            {
                self.blocked = true;
                let mut call = |aim: &mut Aim, out: &mut Out| -> R<()> {
                    out.calls.push(Call { pt: Some(b.pos), norm: Some(b.norm), keep: true });
                    aim.set_aim_point_w(vu0, lim, body, Some(b.pos), Some(b.norm), true)?;
                    out.aims.push(*aim);
                    Ok(())
                };
                call(aim, &mut out)?;
            }
            _ => self.blocked = false,
        }
        Ok(out)
    }
}

/// (lane pplayer5) One entry of the player's target list as func_005AB1C0 reads it: the target's
/// entity a SEAL (`is_seal`), its flags (0x200: seen), driven by the AI, alive, its team mask, its
/// AI awake (neither m_aibit9 nor m_aibit8), GetTargetPosW.
#[derive(Clone, Copy, Debug)]
pub struct AssistTarget {
    pub is_seal: bool,
    pub flags: u32,
    pub ai: bool,
    pub alive: bool,
    pub team: u32,
    pub awake: bool,
    /// GetTargetPosW (spinehi through the node); None: the target's body not posed here (refused where it is read)
    pub pos: Option<[f32; 3]>,
}

/// (lane pplayer5) The world camera as func_005AB1C0 reads it: the VU block's world-to-screen
/// matrix (`mtxWorldToScreen`), the camera's matrix (GetZ: its row 2 the direction, row 3 the
/// place), the fog's near and far.
#[derive(Clone, Copy, Debug)]
pub struct AssistCam {
    pub w2screen: [f32; 16],
    pub mat: [f32; 16],
    pub fog_near: f32,
    pub fog_far: f32,
}

impl AssistCam {
    /// `CCamera::GetScreenPos` (0x290370): the point through the world-to-screen matrix (the port's
    /// CMatrix::Transform: each lane `((r0 x + r1 y) + r2 z) + r3 w`), about the centre (2048 off),
    /// its depth w; none at w <= 1e-5.
    pub fn screen_pos(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        let r = &self.w2screen;
        let v = [p[0], p[1], p[2], 1.0f32];
        let mut o = [0f32; 4];
        for (k, ok) in o.iter_mut().enumerate() {
            let mut acc = r[k] * v[0];
            acc += r[4 + k] * v[1];
            acc += r[8 + k] * v[2];
            *ok = acc + r[12 + k] * v[3];
        }
        if o[3] > 1e-5 {
            let inv = 1.0f32 / o[3];
            Some([o[0] * inv - 2048.0, o[1] * inv - 2048.0, o[3]])
        } else {
            None
        }
    }

    /// `CCamera::GetZ`: (the camera's place - the point) . its direction, the ACC chain.
    pub fn get_z(&self, p: [f32; 3]) -> f32 {
        let mut d = [0f32; 3];
        for k in 0..3 {
            d[k] = (self.mat[12 + k] - p[k]) * self.mat[8 + k];
        }
        let mut acc = 1.0 * d[0];
        acc += 1.0 * d[1];
        acc + 1.0 * d[2]
    }
}

/// (lane pplayer5) `func_005AB1C0(seal, out, from)` (OVL2 0x5AB1C0, seal_env.cpp; CheckDIShoot's
/// assist): none through a scope; of the targets -- SEALs flagged 0x200, AI-driven, alive, of no team
/// of the player's and not bit 17's, awake -- on the screen (its y halved) within 100 of the centre,
/// deeper than 40 and short of the fog's last fifth, within the assist's circle (30, widened inside 85
/// by 9100 x (85 - z)/45 squared units), not behind `from` (its depth) or, with no `from`, within the
/// weapon's range (none: 1e8): the nearest to the centre, its index and GetTargetPosW.
pub fn assist(cam: &AssistCam, targets: &[AssistTarget], team: u32, scope: bool, from: Option<[f32; 3]>, max_range: Option<f32>) -> R<Option<(usize, [f32; 3])>> {
    if scope {
        return Ok(None);
    }
    let mut best = None;
    let mut bestd = 100000000.0f32;
    for (i, t) in targets.iter().enumerate() {
        if !t.is_seal || t.flags & 0x200 == 0 || !t.ai || !t.alive {
            continue;
        }
        if t.team & team != 0 || t.team & 0x20000 != 0 {
            continue;
        }
        if !t.awake {
            continue;
        }
        let pos = t.pos.ok_or("func_005AB1C0: a held target's GetTargetPosW (its body not posed here)")?;
        let Some(mut sp) = cam.screen_pos(pos) else { continue };
        sp[1] *= 0.5;
        let d2 = sp[0] * sp[0] + sp[1] * sp[1];
        if !(d2 < 10000.0) {
            continue;
        }
        let z = cam.get_z(pos);
        let limit = cam.fog_far - 0.2 * (cam.fog_far - cam.fog_near);
        if z <= 40.0 || !(z < limit) {
            continue;
        }
        let mut r2 = 900.0f32;
        if z < 85.0 {
            r2 += 9100.0 * (0.022222223 * (85.0 - z));
        }
        if !(d2 < r2) {
            continue;
        }
        let blocked = match from {
            Some(f) => cam.get_z(f) < z,
            None => max_range.unwrap_or(100000000.0) < z,
        };
        if blocked || !(d2 < bestd) {
            continue;
        }
        bestd = d2;
        best = Some((i, pos));
    }
    Ok(best)
}

/// (lane n49) `PerturbAim(aim, eye, &target->m_accuracy)` (seal_env.cpp's inline of CSealCtrl::PerturbAimVector about
/// the line of sight): the aim moved sideways by `dist * (m_factorX + m_factor * r)` and up by `dist * (m_factorY +
/// m_factor * r')`, r and r' ShootSignedSquareRand's two draws (`rand() - 0x3fffffff` scaled, squared, signed). The
/// accuracy is the TARGET's: an AI's is CAccuracy's constructor's (0, 0, 0.707 tanf(0) = 0) for good -- only CSealCtrl's
/// ThrottlesPreTick (the player's controller) runs SetCurAccuracy --, so both offsets are 0 times a finite distance and
/// the point is the aim exactly (cb-shoot-5 1528: `Aa`'s point is `Ap`'s); the draws are taken all the same. Any other
/// accuracy refuses (the eye, GetNodePos(m_curr_firept), and the side and up frames not written).
pub fn perturb_aim(aim: P, acc: crate::accuracy::Accuracy, draw: &mut dyn FnMut() -> R<i32>) -> R<P> {
    draw()?;
    draw()?;
    if acc != crate::accuracy::Accuracy::default() {
        return Err("PerturbAim with an accuracy other than the constructor's (an AI target's): the eye and frames not written");
    }
    Ok(aim)
}
