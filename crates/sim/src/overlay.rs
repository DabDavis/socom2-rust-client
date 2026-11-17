//! The body's blend overlay (lane S16), written from the decomp's `zbody/body.cpp` (CBlendOverlay's
//! IsTriggerTime, Trigger, Tick, CallbackTick; CBody::ClearBlendOverlay) and `zseal/seal_body.cpp`
//! (CZSealBody::AddBlendOverlay with SetMovingRifleReload / SetMovingPistolReload /
//! SetMovingChangeToPistol / SetMovingChangeToRifle; func_0057A010, Tick's trigger; func_00579EF0,
//! Tick_0's step): `m_overlay`, the one anim the SEAL plays over its blends while it moves -- a
//! reload on the move (MovingRifleReload, MovingPistolReload: events 1, 2), the swap on the move
//! (MovingRifle2Pistol: 6 to the pistol, 5 to the rifle, played backwards) and SOCOM II's four
//! (0x3DF0B0 / 0x3DF0D0: 3, 4; 0x3DF0F0 / 0x3DF0F8: 8, 10, timed by their loop).
//!
//! The overlay is not a blend: the stack is untouched, the pose lays it over the top blend at 1.0
//! once it has started (func_00577EA0) -- `crate::pose` refuses it. Its events' item changes
//! (func_005A60D0, ChangeToPistolMode, func_0057D5E0) are the kit's; their parenting callbacks are
//! the parts' (`Body::run_parenting`). func_005765F0 (the overlay's start and end with the body
//! interpolating: twenty parts' poses saved) is the pose's: counted here (`ov_saves`) and logged
//! (`PartEv::SaveOverlay`, lane S18) for a posed run.

use crate::blend::{ActiveAnim, Callback};
use crate::machine::{Body, Ctx};

type R<T> = Result<T, &'static str>;

/// `CBlendOverlay` with its anim set (`m_anim` null is `None` on the body).
#[derive(Clone, Debug, PartialEq)]
pub struct BlendOverlay {
    /// `m_anim`: the overlay's active anim (its id the overlay's type).
    pub anim: ActiveAnim,
    /// `m_triggerT` (-4: at once), `m_ovlyT` (the time played), `m_state` (0 waiting, 1 forwards,
    /// -1 backwards), `m_event`, `m_callback`.
    pub trigger_t: f32,
    pub ovly_t: f32,
    pub state: i16,
    pub event: i16,
    pub callback: Option<Callback>,
}

/// The parenting callbacks an overlay's event times (`Body::run_parenting`'s numbering, the blend
/// callbacks' own: 1 ParentPistolToRThighAsGearCallback, 2 ParentPistolToRHandCallback, 3
/// func_005A7520).
const CB_THIGH: u32 = 1;
const CB_RHAND: u32 = 2;
const CB_5A7520: u32 = 3;

impl BlendOverlay {
    fn new(anim: ActiveAnim, trigger_t: f32, ovly_t: f32, event: i16) -> BlendOverlay {
        BlendOverlay {
            anim,
            trigger_t,
            ovly_t,
            state: 0,
            event,
            callback: None,
        }
    }

    /// `IsTriggerTime(t0, t1, reverse)`: always with no trigger time (-4), else the time between the
    /// two, around the wrap when they cross.
    fn is_trigger_time(&self, t0: f32, t1: f32, reverse: bool) -> bool {
        let t = self.trigger_t;
        if t == -4.0 {
            return true;
        }
        if reverse {
            if t1 <= t0 {
                return t1 <= t && t <= t0;
            }
            return t1 - 1.0 <= t && t <= t0;
        }
        if !(t1 < t0) {
            return t0 <= t && t <= t1;
        }
        t0 - 1.0 <= t && t <= t1
    }

    /// `Trigger(reverse)`: started once, forwards or backwards (the anim has its script here).
    fn trigger(&mut self, reverse: bool) {
        if self.anim.script.is_some() && self.state == 0 {
            self.state = if reverse { -1 } else { 1 };
        }
    }

    /// `IsTriggerTime(t, dT)`: the callback's fraction within dT (as a fraction of the script's
    /// time) of the anim's, ahead or behind as it runs.
    fn is_callback_time(&self, cx: &Ctx, t: f32, dt: f32) -> R<bool> {
        let c = cx.common(self.anim.script.ok_or("an overlay without its script")?)?;
        let d = dt / (c.time * c.true_loop_time());
        let tf = self.anim.tfrac;
        Ok(if self.state == -1 { tf - d <= t } else { tf + d >= t })
    }
}

impl Body {
    /// `CBody::ClearBlendOverlay()`: the overlay's anim put back, the overlay cleared.
    pub(crate) fn clear_blend_overlay(&mut self) {
        self.ov = None;
        self.overlay = false;
    }

    fn set_overlay(&mut self, o: BlendOverlay) {
        *self.ov_begun.entry(o.anim.id as i32).or_default() += 1;
        self.ov = Some(o);
        self.overlay = true;
    }

    /// `CZSealBody::AddBlendOverlay(type)` (OVL2 0x587780): the type's script (no weapon), an active
    /// anim taken for it, the overlay set for the types the SEAL knows -- an anim taken for any
    /// other is never set (the pool's slot leaks; nothing the machine holds). True: the top blend
    /// (func_00588BC0 answers it).
    pub(crate) fn add_blend_overlay(&mut self, cx: &Ctx, ty: i32) -> R<bool> {
        let Some(s) = cx.script(ty, 0)? else {
            return Ok(false);
        };
        let a = ActiveAnim::new(s, ty as i16);
        let loop_t = cx.common(s)?.loop_time();
        let air = if self.airborne { -4.0 } else { 0.0 };
        let o = if ty == cx.t("MovingRifleReload") {
            Some(BlendOverlay::new(a, -4.0, 0.0, 1))
        } else if ty == cx.t("MovingPistolReload") {
            Some(BlendOverlay::new(a, -4.0, 0.0, 2))
        } else if ty == cx.t("MovingRifle2Pistol") {
            match self.item {
                1 => Some(BlendOverlay::new(a, air, 0.0, 6)),
                2 => Some(BlendOverlay::new(a, air, loop_t, 5)),
                _ => None,
            }
        } else if ty == cx.t("F0B0") {
            Some(BlendOverlay::new(a, -4.0, 0.0, 3))
        } else if ty == cx.t("F0D0") {
            Some(BlendOverlay::new(a, -4.0, 0.0, 4))
        } else if ty == cx.t("F0F0") {
            Some(BlendOverlay::new(a, -4.0, loop_t, 8))
        } else if ty == cx.t("F0F8") {
            Some(BlendOverlay::new(a, -4.0, loop_t, 10))
        } else {
            None
        };
        if let Some(mut o) = o {
            if crate::kit::control() == 3 {
                o.state = 1;
            }
            self.set_overlay(o);
        }
        Ok(self.stack.top().is_some())
    }

    /// Tick's moving cut of a reload or the swap (seal.cpp, CZSealBody::Tick: the top blend a
    /// reload's -- RifleReload, RifleCrouchReload, RifleM203Reload, PistolReload, PistolCrouchReload
    /// -- or 53 when the throttles moved it): the overlay made anew at the blend's time, its anim's
    /// id the moving type, triggered at once. `rifle` the blend played backwards (53's). False: the
    /// type has no overlay.
    pub(crate) fn overlay_from_moving(&mut self, cx: &Ctx, ty: i32, t: f32, rifle: bool) -> R<bool> {
        let (mty, ev) = if ty == cx.t("RifleReload") || ty == cx.t("RifleCrouchReload") || ty == cx.t("RifleM203Reload") {
            (cx.t("MovingRifleReload"), 1)
        } else if ty == cx.t("PistolReload") || ty == cx.t("PistolCrouchReload") {
            (cx.t("MovingPistolReload"), 2)
        } else if ty == 53 {
            (cx.t("MovingRifle2Pistol"), if rifle { 5 } else { 6 })
        } else {
            return Ok(false);
        };
        self.clear_blend_overlay();
        // GetActiveAnim(GetScript(type), -1), then the id set: a missing script is read through
        // null in the game
        let s = cx.script(mty, 0)?.ok_or("the moving overlay's script (the game reads it through null)")?;
        let mut a = ActiveAnim::new(s, -1);
        a.id = mty as i16;
        let lt = cx.common(s)?.loop_time();
        let air = if self.airborne { -4.0 } else { 0.0 };
        let mut o = match ev {
            1 | 2 => BlendOverlay::new(a, -4.0, 0.0, ev),
            5 => BlendOverlay::new(a, air, lt, 5),
            _ => BlendOverlay::new(a, air, 0.0, 6),
        };
        o.ovly_t = t * lt;
        o.trigger_t = -4.0;
        self.set_overlay(o);
        Ok(true)
    }

    /// `func_0057A010(t0, t1)` (Tick's, after the top blend's Propagate): the overlay's trigger time
    /// met -- a dead SEAL's put back; a live one's started by its event (5, 6: the pistol's mode; 6
    /// the item changed over, answered true), func_005765F0 with the body interpolating, `m_10d0`
    /// 0.4, the event's parenting callback timed.
    pub(crate) fn overlay_trigger(&mut self, cx: &Ctx, t0: f32, t1: f32) -> R<bool> {
        let back = self.top()?.flags & crate::blend::flag::REVERSE != 0;
        let Some(o) = &self.ov else {
            return Ok(false);
        };
        if !o.is_trigger_time(t0, t1, back) || o.state != 0 {
            return Ok(false);
        }
        if !self.alive {
            self.clear_blend_overlay();
            return Ok(false);
        }
        let ev = o.event;
        let mut r = false;
        let cb = match ev {
            5 => {
                self.change_to_pistol_mode(false);
                self.ov_mut()?.trigger(true);
                Some((CB_THIGH, 0.79))
            }
            6 => {
                self.change_to_pistol_mode(false);
                self.take_over(cx, crate::machine::ITEM_PISTOL)?;
                r = true;
                self.ov_mut()?.trigger(false);
                Some((CB_RHAND, 0.79))
            }
            8 => {
                self.ov_mut()?.trigger(true);
                Some((CB_5A7520, 0.27))
            }
            10 => {
                self.ov_mut()?.trigger(true);
                Some((CB_RHAND, 0.13))
            }
            _ => {
                self.ov_mut()?.trigger(false);
                None
            }
        };
        if !(self.stack.interp1 <= 0.0) {
            self.ov_saves += 1;
            self.stack.log.0.push(crate::blend::PartEv::SaveOverlay);
        }
        self.m_10d0 = 0.4;
        if let Some((func, tfrac)) = cb {
            self.ov_mut()?.callback = Some(Callback { func, tfrac });
        }
        Ok(r)
    }

    fn ov_mut(&mut self) -> R<&mut BlendOverlay> {
        self.ov.as_mut().ok_or("no overlay")
    }

    /// `func_00579EF0` (Tick_0's first step): the overlay run on by dT (`CBlendOverlay::Tick`: its
    /// time moved by its direction, the anim placed at the time over the script's; put back once
    /// played out -- past its loop forwards, to 0 backwards), and at its end the event's item
    /// change (func_005A60D0: 5 and 8 to the rifle, 6 and 10 to the pistol -- refused), func_005765F0
    /// with the body interpolating, `m_10d0` 0.4.
    pub(crate) fn overlay_tick(&mut self, cx: &Ctx) -> R<()> {
        let dt = self.m_2e0;
        let Some(o) = &mut self.ov else {
            return Ok(());
        };
        let ev = o.event;
        match o.state {
            1 => o.ovly_t += dt,
            -1 => o.ovly_t -= dt,
            _ => return Ok(()),
        }
        let c = cx.common(o.anim.script.ok_or("an overlay without its script")?)?;
        let frac = o.ovly_t / c.time;
        let done = o.ovly_t / c.loop_time();
        let ended = if o.state == -1 { done <= 0.0 } else { !(done < 1.0) };
        if !ended {
            o.anim.set_frac(c, frac);
            return Ok(());
        }
        self.clear_blend_overlay();
        match ev {
            5 => self.change_mode(cx, crate::machine::ITEM_RIFLE)?,
            6 => self.change_mode(cx, crate::machine::ITEM_PISTOL)?,
            8 | 10 => return Err("an overlay's end with func_005A60D0's mode 4 (SOCOM II's grenade overlays): not written"),
            _ => {}
        }
        if !(self.stack.interp1 <= 0.0) {
            self.ov_saves += 1;
            self.stack.log.0.push(crate::blend::PartEv::SaveOverlay);
        }
        self.m_10d0 = 0.4;
        Ok(())
    }

    /// `m_overlay.CallbackTick(this, m_2e0)` (Tick_0, after the top blend's callbacks): the
    /// overlay's parenting callback run once its time comes, then cleared.
    pub(crate) fn overlay_callback_tick(&mut self, cx: &Ctx) -> R<()> {
        let dt = self.m_2e0;
        let Some(o) = &self.ov else {
            return Ok(());
        };
        let Some(cb) = o.callback else {
            return Ok(());
        };
        if o.is_callback_time(cx, cb.tfrac, dt)? {
            self.run_parenting(cb.func)?;
            self.ov_mut()?.callback = None;
        }
        Ok(())
    }

    /// The overlay's anim id when it has its script (`m_overlay.m_anim && m_anim->m_anim`).
    pub(crate) fn overlay_id(&self) -> Option<i32> {
        self.ov.as_ref().filter(|o| o.anim.script.is_some()).map(|o| o.anim.id as i32)
    }
}
