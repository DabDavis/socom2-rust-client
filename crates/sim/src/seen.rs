//! Lane sense2: CSealCtrlAi::OnSetTargetVisible (seal_sensors.cpp, OVL2 0x5CA470) -- what a target
//! seen or lost does to the target's flags and sighting time, and the requests it makes of the AI:
//! the react test's callout ([`crate::airand::react`]: func_00605770 at once or by
//! `SensorChance(0.25)`), a Navy SEAL's or the enemy's callout (EnemyCallout), the sighting counted,
//! the rush/armed mark (0x400) and its sound (64), the AI's event reset, the AI's own target told,
//! the alertness asked (SetAiAware(SPECIFIC, 0, aware) seen; SetAiAware(DIRECTION, 0, -1) lost) and,
//! lost while it is the AI's own target, the event of kind 2 for `Rfloat(1, 3)` seconds.
//!
//! The flags: bit 1 (2) the ray's fresh sighting (`di ? diNonVolCount > 0 : true`), bit 8 (0x100) heard /
//! seen once, bit 9 (0x200) visible, bit 10 (0x400) rushing or armed beyond 250, bit 11 (0x800) seen
//! for longer than the AI's `target_delay` (cleared once lost for 5 s); `m_unk20` the clock at a fresh
//! sighting (func_005750B0: theMission's clock).
//!
//! CSealCtrl::OnSetTargetVisible (the base, the player's and a non-AI's: OVL2 0x5CA170) is
//! [`on_visible_base`]: bits 1 and 9, the squad told (message 0) of a seen enemy, and offline the
//! hostage/escortee and turret anchors shown.

use crate::airand::{React, ReactIn, ReactNeg, react};

/// What the body reads besides the react test's inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SeenIn {
    /// `di ? diNonVolCount > 0 : true`: the ray's non-volume hits (none given: fresh)
    pub fresh: bool,
    /// the target's team shares a bit with the AI's
    pub friendly: bool,
    /// the target is a SEAL (SensorSeal)
    pub seal: bool,
    /// the target SEAL's AI in AI_STATE_RUSH
    pub rushing: bool,
    /// the target SEAL's GetWeaponState (1: armed)
    pub weapon_state: i32,
    pub unk20: f32,
    /// the AI's params' target_delay (character.rdr)
    pub target_delay: f32,
    /// the AI's own target is this one (`*m_67c == target.m_ent`)
    pub current: bool,
    /// Bit16(this) && NotBit17(this): sound 64 allowed
    pub sound64: bool,
    /// the AI's target's aim bit (CAiTarget's word at 0x30, bit 0): func_0060A6A0 on the same target puts
    /// it back as 0x800 -- it is the target's 0x800 when the AI took it (SetTarget), not on the line
    pub aim_bit: Option<bool>,
}

/// What the body did and asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SeenOut {
    pub flags: u32,
    pub unk20: f32,
    /// the react test's outcome (seen, not before)
    pub react: Option<React>,
    /// EnemyCallout(target, player) (a Navy SEAL) or EnemyCallout(target, 0)
    pub callout: Option<bool>,
    /// m_stats.IncrTimesSeen(1) on the target SEAL
    pub times_seen: bool,
    /// PlayAiSound(64, 1.0, -1)
    pub sound64: bool,
    /// m_event.Initalize()
    pub event_reset: bool,
    /// the AI's target's OnSetVisible(seen)
    pub own_visible: Option<bool>,
    /// func_0060A6A0(mine, &target) at the end: the target the AI's own (the same entity: not changed),
    /// its 0x800 then the aim bit's -- None when the aim bit was not given (`aim_refused`)
    pub own_update: bool,
    /// lane ai25: the flags func_0060A6A0 copies into the AI's own target (`m_target.m_flags = t->m_flags`) --
    /// the entry's BEFORE the aim bit is put back on it (the copy comes first): the own target's 0x800 is the
    /// time's (seen past target_delay), the entry's the aim bit's. Valid when `own_update`.
    pub copied: u32,
    pub aim_refused: bool,
    /// SetAiAware(level, 0, time): (4 SPECIFIC, -1 at once near and unaware / 0) or (3 DIRECTION, -1) -- AI_AWARE's
    /// numbers (zseal.h: AIA_DIRECTION 3, AIA_SPECIFIC 4; lane sense2 had written 3 and 1)
    pub aware: Option<(u8, f32)>,
    /// SetAiEvent(2, Rfloat(1, 3), &target's place): one draw
    pub lost_event: bool,
}

/// CSealCtrlAi::OnSetTargetVisible. `r` the react test's inputs (the W line's); `s` the rest. The
/// react test's chance and the callouts' draws are the caller's ([`crate::airand`]); `chance` answers
/// the 0.25 when the test reaches it (the aware time then 0, func_00605770 called when it comes up).
pub fn on_visible(r: &ReactIn, s: &SeenIn, chance: impl FnOnce() -> bool) -> SeenOut {
    let mut o = SeenOut { flags: r.flags, unk20: s.unk20, ..Default::default() };
    let f = &mut o.flags;
    if s.fresh {
        *f |= 2;
    } else {
        *f &= !2;
    }
    let valid = r.tg.valid;
    if r.visible {
        let heard = *f & 0x100 != 0;
        let mut aware = 0.0f32;
        if *f & 0x200 == 0 {
            if r.navy {
                o.callout = Some(true);
            } else {
                let rx = react(&ReactIn { flags: *f, ..*r }, ReactNeg::default());
                o.react = Some(rx);
                match rx {
                    React::Callout => aware = -1.0,
                    React::Chance => {
                        let _ = chance();
                        aware = 0.0;
                    }
                    React::None => {}
                }
                o.callout = Some(false);
            }
            if s.seal && !s.friendly && !heard {
                o.times_seen = true;
            }
            if *f & 0x400 == 0 && s.seal && !s.friendly {
                if r.dist_sq < 62500.0 {
                    if s.rushing {
                        *f |= 0x400;
                    }
                } else if s.weapon_state == 1 {
                    *f |= 0x400;
                    o.sound64 = s.sound64;
                }
            }
            *f |= 0x100;
            o.event_reset = true;
            o.unk20 = r.clock;
            if s.current {
                o.own_visible = Some(true);
            }
        }
        if !(r.clock - o.unk20 <= s.target_delay) {
            *f |= 0x800;
        }
        *f |= 0x200;
        o.aware = Some((crate::aware::SPECIFIC, aware));
        o.own_update = valid && s.current;
        aim(&mut o, s);
    } else {
        if *f & 0x200 != 0 {
            if s.current && valid {
                o.lost_event = true;
                o.own_visible = Some(false);
            }
            o.aware = Some((crate::aware::DIRECTION, -1.0));
        }
        if !(r.clock - o.unk20 <= 5.0) {
            *f &= !0x800;
        }
        *f &= !0x200;
        o.own_update = s.current;
        aim(&mut o, s);
    }
    o
}

/// func_0060A6A0 on the AI's own target (the same entity): the target's 0x800 the aim bit's.
fn aim(o: &mut SeenOut, s: &SeenIn) {
    if !o.own_update {
        return;
    }
    o.copied = o.flags;
    match s.aim_bit {
        Some(true) => o.flags |= 0x800,
        Some(false) => o.flags &= !0x800,
        None => o.aim_refused = true,
    }
}

/// CSealCtrl::OnSetTargetVisible's bits: 1 (2) fresh, 9 (0x200) visible.
pub fn on_visible_base(flags: u32, fresh: bool, visible: bool) -> u32 {
    let mut f = flags;
    if fresh {
        f |= 2;
    } else {
        f &= !2;
    }
    if visible { f | 0x200 } else { f & !0x200 }
}

/// Lane sense3: the AI's own target as func_0060A6A0 keeps it (ai_target.cpp, CAiTarget::SetTarget's and
/// OnSetTargetVisible's call): its entity (`m_target.m_ent`, 0 none) and `m_aimBits` (0x30; the constructor's 0)
/// -- bit 0 the 0x800 of the target it took when it changed to it, put back on the same target's flags at every
/// later call. Held to the port's `[ai] Ta C` lines' `ab` (`tests/aimbit_record.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimTarget {
    pub ent: u32,
    pub bits: u32,
}

impl AimTarget {
    /// func_0060A6A0(self, t): `t` the target's (entity, flags) or none. Answers whether the target changed
    /// (SameTarget: the same pointer or the same entity; none against a held one changes) and the target's flags
    /// after (a changed target's untouched, the same one's 0x800 the bit's).
    pub fn set(&mut self, t: Option<(u32, u32)>) -> (bool, Option<u32>) {
        let Some((ent, flags)) = t else {
            self.ent = 0;
            return (true, None);
        };
        let changed = ent != self.ent;
        self.ent = ent;
        if changed {
            if flags & 0x800 != 0 {
                self.bits |= 1;
            } else {
                self.bits &= !1;
            }
            (true, Some(flags))
        } else {
            let f = if self.bits & 1 != 0 { flags | 0x800 } else { flags & !0x800 };
            (false, Some(f))
        }
    }

    /// The aim bit [`SeenIn::aim_bit`] takes on the AI's own target.
    pub fn bit(&self) -> bool {
        self.bits & 1 != 0
    }
}

/// func_0060B7F0 (ai_target.cpp, OVL2 0x60B7F0): what a target is worth to an entity -- 0 at 1000 or more (`dist_sq`
/// 1e6); an enemy 0.1, 0.3 more for the 0x400 mark, 0.3 more when `vec` (the CTarget's m_vec) lies along the target's
/// node row 2 (`fwd`), halved when `vec.y` drops below -20; a friend -1 -- all scaled by `1 - 1e-6 dist_sq`.
pub fn threat(dist_sq: f32, enemy: bool, flags: u32, vec: [f32; 3], fwd: [f32; 3]) -> f32 {
    let mut r = 0.0f32;
    if dist_sq < 1_000_000.0 {
        if enemy {
            r = 0.1;
            if flags & 0x400 != 0 {
                r += 0.3;
            }
            if vec[0] * fwd[0] + vec[1] * fwd[1] + vec[2] * fwd[2] > 0.0 {
                r += 0.3;
            }
            if vec[1] < -20.0 {
                r *= 0.5;
            }
        } else {
            r = -1.0;
        }
        r *= 1.0 - 0.000001f32 * dist_sq;
    }
    r
}
