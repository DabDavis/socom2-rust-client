//! The blend machine (lane S4), written from the decomp's `zseal/seal_body.cpp` and `seal.cpp`:
//! the body choosing its own anims -- PreTick's UpdateStance (func_00552EC0's test, Stand / Crouch /
//! Prone and their `_0` pushes), Tick's anim step (CheckAnim, SealAnim and the state handlers
//! InStateStand / InStateCrouch / InStateProne with StandStill, StandTurning, the moves
//! (MoveControl, CrouchMoveControl, MixAnims, func_00583350), TurnControl, ProneControl,
//! UpdateQuadrant, SmoothXZThrottles, IsStopped) and Tick_0's step of the top blend into `m_velM`
//! (Propagate, Synch, GetVelocity, the quadrant hold, the turn in place's root travel); the stack's
//! own operations (func_00588BC0's push, CZSealBody::PopBlend, ClearStack, ClearToBase) on
//! `crate::blend`.
//!
//! The body is any SEAL's (the AI's lane drives the same one from its controller): what the
//! machine asks of the world goes through [`Env`] -- OKToStand's ray, func_0054D620's probes, the
//! slope's throttle turn, the posed root -- each refused where it is not written.
//!
//! Refused (`Err`), never guessed: the special anim sets (0x44D3F8 defuse, 0x44D408, 0x44D410
//! turret), the pistol and the item anims, the overlay (`m_overlay`), a carry, a climb's
//! or ladder's or fall's blend (ClimbOver, 44, 46, 0x3DEF40/50/60, the CQB and death families),
//! the hang, the ladder and the air (InStateHang, InStateClimbLadder, InAirControl), the jump and
//! the action button, a blend callback's run, the homing, stunned, a weighted variant.

use crate::blend::{self, ActiveAnim, Blend, ScriptRef, Stack, flag};
use crate::record::hexf;
use gamez::animset::{AnimSets, Blendable, MoveBlends};
use gamez::motion::Motion;
use std::collections::HashMap;

type R<T> = Result<T, &'static str>;

/// (lane aibody) Whether the SEAL's controller is an AI's (`m_control->IsAi()`): not a word of the record's `k`
/// lines (a seed from one leaves it off), so two bodies compare equal whatever it holds.
#[derive(Clone, Copy, Debug, Default)]
pub struct AiCtl(pub bool);

impl PartialEq for AiCtl {
    fn eq(&self, _: &AiCtl) -> bool {
        true
    }
}

/// (lane n50) What an AI's UpdateStance dive (func_0057E540 in place of Prone) reads beyond the machine: m_velW (the
/// last tick's) and the posed root's height (m_fac), handed in before PreTick. Not state the record holds: always equal.
#[derive(Clone, Copy, Debug, Default)]
pub struct DiveIn(pub Option<([f32; 3], Option<f32>)>);

impl PartialEq for DiveIn {
    fn eq(&self, _: &DiveIn) -> bool {
        true
    }
}

/// (lane n37) The ZAnims the body's archive callbacks started (CZBodyAnimBlend::CallbackTick: `ActivateArg(1, 2,
/// root's parent node)`), by name, in the order the tick made them -- the caller's to start and drain. Not state the
/// record holds: always equal.
#[derive(Clone, Debug, Default)]
pub struct ZCalls(pub Vec<Vec<u8>>);

impl PartialEq for ZCalls {
    fn eq(&self, _: &ZCalls) -> bool {
        true
    }
}

/// The body's machine state (`CZSealBody`'s fields the machine reads and writes) -- what the
/// record's `k<phase>` line holds, plus the inputs the tick hands it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    /// (lane aibody) the controller an AI's: SmoothXZThrottles leaves the throttles as they are, CanInterrupt
    /// refuses the AI's five anims and PistolStand2Prone
    pub ai: AiCtl,
    pub zcalls: ZCalls,
    /// (lane n50) the AI's dive inputs for UpdateStance (`DiveIn`)
    pub dive_in: DiveIn,
    /// The blends, the interpolations and `m_state` (`stack.state`).
    pub stack: Stack,
    /// (lane pplayer9) `m_iszooming` (CanFire's test): the player's zoom's (`Player::zoom`), copied
    /// in before the body's tick.
    pub iszooming: bool,
    pub desired_state: i32,
    pub stance_changed: bool,
    pub is_moving: bool,
    pub is_turning: bool,
    pub was_turning: bool,
    pub limp: bool,
    pub prevx: f32,
    pub prevz: f32,
    pub quadrant: i16,
    pub lastquadrant: i16,
    pub last_foot: i16,
    pub curblend: i16,
    pub bit_21c_2: bool,
    /// (lane pplayer11) The SEAL's health for HandleFallingDamage (`m_ffc`, `m_1014`, `m_health`, `m_isAlive`):
    /// the caller's copy in before the tick and out after (None: a hurting landing refused).
    pub fall_health: Option<crate::damage::Health>,
    /// (lane n50) CSealCtrl::OnSetHealth's pain cry on a landing's SetHealth (PlayAiSound(59, 1.0): PlayAt's pain arm)
    /// and OnDeath's (60) on a landing that kills: whether each draws -- its sound a CSndGroup and the body's m_painWait
    /// 0 -- the caller's, from the voices, in before the tick (None: a landing that changes the health refused); and the
    /// draw it made, (the kind, the stream's state before, the value), out after it (the caller plays the cry on that
    /// draw: the group's weights, m_painWait)
    pub fall_pain: Option<[bool; 2]>,
    pub fall_pain_drawn: Option<(usize, u64, i32)>,
    /// (lane aibody19) ai::ANIMATE's anims the mission's walk asked this frame (anim, the block's stance byte), pushed
    /// by the body's frame after its PreTick (`Player::walk_anims_run`), and the top blend's m_animType the walk read
    /// (state 4's wait) -- the frame's start: the walk runs after entity_pre_tick, so a PreTick that changes the top
    /// refuses rather than answering the walk late
    pub walk_anims: Vec<WalkOp>,
    /// (lane aibody20) the set a walk's BindAnimSet bound in this frame (the caller's Setup takes it after the frame:
    /// its Ctx is the frame's)
    pub bound_set: Option<usize>,
    pub walk_top: Option<i32>,
    /// (lane aibody19) the walk's pushes taken (func_00588BC0 asked) and skipped (the anim already the top's)
    pub walk_pushed: (u32, u32),
    /// (lane pplayer12) A landing killed the SEAL (HandleFallingDamage's death with a share above 0): the caller's
    /// func_00547AA0 (the kill credited to the player) and func_00547A90 (the kind 253); cleared by the caller.
    pub fall_death: bool,
    pub f60: f32,
    pub f64: f32,
    pub f68: f32,
    pub f6c: f32,
    /// `m_turnip`: up, hold, down, current.
    pub turnip: [f32; 4],
    /// The bound set against the five it is tested against: 1 default, 2 m_530, 4 0x44D3F8,
    /// 8 0x44D408, 16 0x44D410.
    pub animset: u32,
    /// (lane aibody20) `m_530` and `m_default_animset` as set indices (`None`: not known -- a record's body): the
    /// constructor's func_0058C600 makes both the type's first set; BindAnimSet keeps the old set as the default.
    pub set_530: Option<usize>,
    pub set_default: Option<usize>,
    pub item: i32,
    pub weapon_id: i32,
    pub alive: bool,
    pub airborne: bool,
    pub overlay: bool,
    pub action_jump: bool,
    pub fc80: f32,
    pub m_10d0: f32,
    pub inwater: bool,
    pub waterdepth: f32,
    // -- not on the k line: the tick's inputs and the velocity
    pub desired_stance: i32,
    pub vel_m: [f32; 3],
    /// (lane ai10) the controller's m_fudge_velM as ComputeNextPosition reads it (an AI's: PathFollowTick's push
    /// onto its leg; the player's never set) -- added to velM there and zeroed
    pub fudge_m: [f32; 3],
    /// (lane ai12) the controller's m_fudge_velW: added to m_next_velw after the quaternion's Apply, then zeroed
    /// (an AI's func_00557190 SetFudgeVelW; the player's never set)
    pub fudge_w: [f32; 3],
    pub m_23c: f32,
    pub m_240: f32,
    pub m_244: f32,
    pub m_2e0: f32,
    /// The root's place the tick before (Tick_0's `RootPrev`), when this side posed it.
    pub root_prev: Option<[f32; 3]>,
    pub stunned: bool,
    /// (lane n50) `m_14d0`: the hits a dead SEAL has shown as twitches (WeaponHitAnim's corpse arm; PostTick zeroes it while
    /// alive)
    pub twitches: u8,
    /// `m_curr_firepos` (func_00552EC0's crouch probe's reach).
    pub firepos: [f32; 3],
    /// TurnSetup calls (lane S6: the foot pin's latches cleared), counted.
    pub turn_setups: u32,
    /// Lane S8: the jump's and the fall's state (the record's `fl` and `pq` groups; the tick's
    /// inputs until the fall is written here).
    pub fall: Fall,
    /// Lane S10: the player's kit as the hot swap and the reload read it (`crate::kit`; off for a
    /// body the caller gives none -- the AI's).
    pub kit: crate::kit::Kit,
    /// `m_wep_seq.Weight()` as Tick_0 reads it (the tick's input: the weapon-up's sequence is not
    /// written).
    pub wep_w: f32,
    /// Lane S16: the blend overlay (`m_overlay`: `crate::overlay`) and whether the k line carried
    /// it (socom-port lane S16's `ov` group: then `overlay` is this side's, not the record's);
    /// func_005765F0's saves made here (the pose's: counted).
    pub ov: Option<crate::overlay::BlendOverlay>,
    pub ov_traced: bool,
    pub ov_saves: u32,
    /// The overlays begun here by type (for the report).
    pub ov_begun: std::collections::BTreeMap<i32, u32>,
    /// IsChangingWeapons(true) as Tick_0 leaves the top blend (the pose's weapon slots; `None`
    /// refused there).
    pub changing_now: Option<bool>,
    /// Lane S26: peeks begun here (func_0057D810's pushes), for the report; the root part's height
    /// at PreTick from the record's last `d` pose (func_00596D60's, a run not posed).
    pub peeks_begun: u32,
    pub root_y_fed: Option<f32>,
    /// (lane pplayer5) func_0059B440 stood the SEAL on its ground hit this tick (the branch that
    /// also keeps the ground's normal in m_1344 and the polygon's inside bit: the caller's, who holds
    /// the hit).
    pub stood: bool,
}

/// The jump's and the fall's fields of `CZSealBody` (lane S8; the names the decomp's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fall {
    pub m_133c: f32,
    /// The wait before another jump (func_0057E1B0 sets 0.4).
    pub m_135c: f32,
    pub m_1360: f32,
    pub m_1364: f32,
    /// The velocity kept as a jump starts.
    pub m_1350: [f32; 3],
    pub bit9: bool,
    pub bit10: bool,
    pub bit14: bool,
    /// `m_1344.y`: the ground's normal's height (the jump's slope test against max_slope's cosine).
    pub m_1344_y: f32,
    /// `m_1090`'s node set (a held hit: the jump in place).
    pub held_1090: bool,
    /// `m_velW` (the velocity the jump keeps).
    pub vel_w: [f32; 3],
    /// theCharacterDynamics' `m_maxSlopeCos`, `m_jumpFactor`, `m_gravity`.
    pub max_slope_cos: f32,
    pub jump_factor: f32,
    pub gravity: f32,
    /// A body carried (`m_carry`).
    pub carry: bool,
    /// `m_alt`, `m_jumped`, `m_1340` (the slide's), the health (alive above 0: `m_health`'s sign).
    pub m_alt: f32,
    pub jumped: bool,
    pub m_1340: f32,
    /// `m_last_altitude` as Tick finds it: a hit (its height and its material's FOOT_STEP_OFFSET),
    /// or none.
    pub alt_hit: Option<(f32, Option<f32>)>,
    /// theCharacterDynamics' `m_groundTouchDistance`, `m_landSpeed[3]`, `m_landHardFallRate`.
    pub ground_touch: f32,
    pub land_speed: [f32; 3],
    pub land_hard_fall_rate: f32,
    /// PostCheckDIDown's speed handed to a landing (for the report).
    pub speed: f32,
    /// (lane pplayer3) `m_fac`, `m_used_vel_y`, `m_fix_skel_y`: func_0059AFD0's and func_0059B870's
    /// (the root's height followed, the skeleton fixed once).
    pub m_fac: f32,
    pub used_vel_y: bool,
    pub fix_skel_y: bool,
}

impl Body {
    /// A `k<phase>` line's fields (after the kind).
    pub fn parse(t: &[&str]) -> Option<Body> {
        let mut i = 0usize;
        let mut nx = || {
            let v = t.get(i).copied();
            i += 1;
            v
        };
        if nx()? != "body" {
            return None;
        }
        let mut b = Body::default();
        let int = |s: Option<&str>| s?.parse::<i32>().ok();
        let fl = |s: Option<&str>| hexf(s?);
        b.stack.state = int(nx())?;
        b.desired_state = int(nx())?;
        b.stance_changed = int(nx())? != 0;
        b.is_moving = int(nx())? != 0;
        b.is_turning = int(nx())? != 0;
        b.was_turning = int(nx())? != 0;
        b.limp = int(nx())? != 0;
        b.prevx = fl(nx())?;
        b.prevz = fl(nx())?;
        b.quadrant = int(nx())? as i16;
        b.lastquadrant = int(nx())? as i16;
        b.last_foot = int(nx())? as i16;
        b.curblend = int(nx())? as i16;
        b.stack.interp1 = fl(nx())?;
        b.stack.interp2 = fl(nx())?;
        b.bit_21c_2 = int(nx())? != 0;
        b.f60 = fl(nx())?;
        b.f64 = fl(nx())?;
        b.f68 = fl(nx())?;
        b.f6c = fl(nx())?;
        for k in 0..4 {
            b.turnip[k] = fl(nx())?;
        }
        b.animset = u32::from_str_radix(nx()?, 16).ok()?;
        b.item = int(nx())?;
        b.weapon_id = int(nx())?;
        b.alive = int(nx())? != 0;
        b.airborne = int(nx())? != 0;
        b.overlay = int(nx())? != 0;
        b.action_jump = int(nx())? != 0;
        b.fc80 = fl(nx())?;
        b.m_10d0 = fl(nx())?;
        b.inwater = int(nx())? != 0;
        b.waterdepth = fl(nx())?;
        while let Some(k) = nx() {
            match k {
                "bl" => {
                    let mut bl = Blend::cleared();
                    bl.anim_type = int(nx())? as i16;
                    bl.state = int(nx())? as i8;
                    bl.ctrl = int(nx())? as i8;
                    bl.flags = u16::from_str_radix(nx()?, 16).ok()?;
                    bl.tfrac = fl(nx())?;
                    bl.quit_t = fl(nx())?;
                    bl.m_2e = int(nx())? as i16;
                    let cb = int(nx())? != 0;
                    let cbt = fl(nx())?;
                    if cb {
                        bl.callback = Some(blend::Callback { func: 0, tfrac: cbt });
                    }
                    bl.homing = int(nx())? != 0;
                    for k in 0..3 {
                        bl.dpos[k] = fl(nx())?;
                    }
                    for k in 0..3 {
                        bl.drot[k] = fl(nx())?;
                    }
                    let _n = int(nx())?;
                    b.stack.blends.push(bl);
                }
                "ov" => {
                    b.ov_traced = true;
                    let id = nx()?;
                    if id == "-" {
                        continue;
                    }
                    let id = id.parse::<i32>().ok()? as i16;
                    let sid = int(nx())?;
                    let arch = int(nx())?;
                    let mut a = ActiveAnim::new(
                        ScriptRef {
                            arch: arch as u8,
                            rdr: sid as u16,
                        },
                        id,
                    );
                    if sid < 0 {
                        a.script = None;
                    }
                    a.wt = fl(nx())?;
                    a.dfrac = fl(nx())?;
                    a.tfrac = fl(nx())?;
                    a.script_wt = fl(nx())?;
                    a.frame = int(nx())? as i16;
                    a.ffrac = fl(nx())?;
                    a.playback = fl(nx())?;
                    a.bit0 = int(nx())? != 0;
                    a.bit1 = int(nx())? != 0;
                    let trigger_t = fl(nx())?;
                    let ovly_t = fl(nx())?;
                    let state = int(nx())? as i16;
                    let event = int(nx())? as i16;
                    let cb = int(nx())? != 0;
                    let cbt = fl(nx())?;
                    b.ov = Some(crate::overlay::BlendOverlay {
                        anim: a,
                        trigger_t,
                        ovly_t,
                        state,
                        event,
                        callback: cb.then_some(blend::Callback { func: 0, tfrac: cbt }),
                    });
                }
                "aa" => {
                    let id = int(nx())? as i16;
                    let sid = int(nx())?;
                    let arch = int(nx())?;
                    let mut a = ActiveAnim::new(
                        ScriptRef {
                            arch: arch as u8,
                            rdr: sid as u16,
                        },
                        id,
                    );
                    if sid < 0 {
                        a.script = None;
                    }
                    a.wt = fl(nx())?;
                    a.dfrac = fl(nx())?;
                    a.tfrac = fl(nx())?;
                    a.script_wt = fl(nx())?;
                    a.frame = int(nx())? as i16;
                    a.ffrac = fl(nx())?;
                    a.playback = fl(nx())?;
                    a.bit0 = int(nx())? != 0;
                    a.bit1 = int(nx())? != 0;
                    let no = int(nx())?;
                    for _ in 0..no {
                        let s = int(nx())?;
                        let w = fl(nx())?;
                        a.overlays.push(((s >= 0).then_some(ScriptRef { arch: 0, rdr: s as u16 }), w));
                    }
                    b.stack.blends.last_mut()?.anims.push(a);
                }
                _ => return None,
            }
        }
        Some(b)
    }

    /// The k line's fields compared (the tick's inputs and the callback's function aside): the
    /// first that differs, named.
    pub fn diff(&self, o: &Body) -> Option<String> {
        macro_rules! c {
            ($($f:ident).+) => {
                if format!("{:?}", self.$($f).+) != format!("{:?}", o.$($f).+) {
                    return Some(format!("{} {:?}, the port's {:?}", stringify!($($f).+), self.$($f).+, o.$($f).+));
                }
            };
        }
        c!(stack.state);
        c!(desired_state);
        c!(stance_changed);
        c!(is_moving);
        c!(is_turning);
        c!(was_turning);
        c!(limp);
        c!(curblend);
        c!(item);
        c!(quadrant);
        c!(lastquadrant);
        c!(last_foot);
        c!(bit_21c_2);
        if self.stack.blends.len() != o.stack.blends.len() {
            let ty = |b: &Body| b.stack.blends.iter().map(|x| x.anim_type).collect::<Vec<_>>();
            return Some(format!("blends {:?}, the port's {:?}", ty(self), ty(o)));
        }
        for (k, (x, y)) in self.stack.blends.iter().zip(&o.stack.blends).enumerate() {
            let strip = |b: &Blend| {
                let mut b = b.clone();
                if let Some(c) = &mut b.callback {
                    c.func = 0;
                }
                b
            };
            let (x, y) = (strip(x), strip(y));
            if format!("{:?}", bits_blend(&x)) != format!("{:?}", bits_blend(&y)) {
                return Some(format!("blend {k}: {x:?}\n  the port's {y:?}"));
            }
        }
        c!(prevx);
        c!(prevz);
        c!(stack.interp1);
        c!(stack.interp2);
        c!(f60);
        c!(f64);
        c!(f68);
        c!(f6c);
        c!(turnip);
        if o.ov_traced {
            c!(overlay);
            // lane S16: the overlay whole (its callback's function aside), and m_10d0 (its starts
            // and ends set it)
            let strip = |b: &Body| {
                b.ov.clone().map(|mut x| {
                    if let Some(c) = &mut x.callback {
                        c.func = 0;
                    }
                    let f = |v: f32| v.to_bits();
                    let a = &x.anim;
                    format!(
                        "{} {:?} {:x} {:x} {:x} {:x} {} {:x} {:x} {} {} {:x} {:x} {} {} {:?}",
                        a.id,
                        a.script.map(|s| (s.arch, s.rdr)),
                        f(a.wt),
                        f(a.dfrac),
                        f(a.tfrac),
                        f(a.script_wt),
                        a.frame,
                        f(a.ffrac),
                        f(a.playback),
                        a.bit0,
                        a.bit1,
                        f(x.trigger_t),
                        f(x.ovly_t),
                        x.state,
                        x.event,
                        x.callback.map(|c| f(c.tfrac))
                    )
                })
            };
            if strip(self) != strip(o) {
                return Some(format!("the overlay {:?}, the port's {:?}", strip(self), strip(o)));
            }
            c!(m_10d0);
        }
        None
    }
}

/// A blend with its floats as bits (so -0 and NaN compare exactly).
fn bits_blend(b: &Blend) -> String {
    let f = |v: f32| v.to_bits();
    let mut s = format!(
        "{} {} {} {:x} {:x} {:x} {} {:?} {} {:?} {:?} |",
        b.anim_type,
        b.state,
        b.ctrl,
        b.flags,
        f(b.tfrac),
        f(b.quit_t),
        b.m_2e,
        b.callback.map(|c| f(c.tfrac)),
        b.homing,
        b.dpos.map(f),
        b.drot.map(f)
    );
    for a in &b.anims {
        s += &format!(
            " {} {:?} {:x} {:x} {:x} {:x} {} {:x} {:x} {} {} {:?}",
            a.id,
            a.script.map(|s| (s.arch, s.rdr)),
            f(a.wt),
            f(a.dfrac),
            f(a.tfrac),
            f(a.script_wt),
            a.frame,
            f(a.ffrac),
            f(a.playback),
            a.bit0,
            a.bit1,
            // (lane S14: each overlay's script and weight, the record's archive unknown)
            a.overlays.iter().map(|(s, w)| (s.map(|s| s.rdr), f(*w))).collect::<Vec<_>>()
        );
    }
    s
}

/// (lane aibody20) What the walk asked of a body, in the walk's order, run by its frame after its PreTick:
/// ai::ANIMATE's push (the anim, the block's stance byte) or ai::SETANIMSET's func_0058C4B0 (the set found by name,
/// CTSetAnimSet's flag 4).
#[derive(Clone, Debug, PartialEq)]
pub enum WalkOp {
    Anim(i32, u8),
    Bind(usize, bool),
}

/// What the machine reads that is not the body's: the scripts, the bound set and its move blends,
/// the anim types the game reads as variables (OVL1 data set by name: the record's `T` line), the
/// throttles' slacks and easing rates.
pub struct Ctx<'a> {
    pub motion: &'a Motion,
    pub sets: &'a AnimSets,
    /// (lane aibody20) the bound set and its move blends in cells: CZSealBody::BindAnimSet (ai::SETANIMSET's
    /// func_0058C4B0) rebinds them in the middle of a frame ([`Body::bind_anim_set`]), and the rest of the frame reads
    /// the new set.
    pub set: std::cell::Cell<usize>,
    pub moves: std::cell::Cell<MoveBlends>,
    pub types: HashMap<String, i32>,
    /// `data_003F3428`, `data_003F3420`.
    pub slack: f32,
    pub slack_t: f32,
    /// theCharacterDynamics + 0x44, 0x48, 0x4C, 0x50.
    pub ease: [f32; 4],
    /// theCharacterDynamics' `m_minWaterFactor`, `m_waterFactorSlope`.
    pub water: [f32; 2],
    /// dynamics.rdr's `step_height`.
    pub step_height: f32,
    /// The weighted variants' picks (PickVariant's `rand()` draw, which no model here can make):
    /// the scripts the record's blends hold, by anim id -- set per phase by the caller; a draw with
    /// no pick is refused.
    pub picks: std::cell::RefCell<Vec<(i16, ScriptRef)>>,
    /// Lane S8: PickVariant's draws -- when set, every weighted pick is made here from the
    /// record's `rand()` draw (the `[rand]` line inside the port's PickVariant) in place of
    /// [`Ctx::picks`]; the record's answer is checked.
    pub draws: std::cell::RefCell<Option<Draws>>,
}

/// newlib's LCG multiplier's inverse mod 2^64 ([`Draws::own`] steps the stream back).
const LCG_A_INV: u64 = {
    let a: u64 = 6_364_136_223_846_793_005;
    let mut x = a;
    let mut i = 0;
    while i < 6 {
        x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
        i += 1;
    }
    x
};
const _: () = assert!(6_364_136_223_846_793_005u64.wrapping_mul(LCG_A_INV) == 1);

/// The record's weighted PickVariant draws for a phase, consumed in order ([`Ctx::draws`]).
#[derive(Clone, Debug, Default)]
pub struct Draws {
    /// (kind, the draw, the port's pick)
    pub queue: std::collections::VecDeque<(i32, i32, i32)>,
    /// Picks made here, equal to the port's, the first that is not.
    pub made: usize,
    pub same: usize,
    pub first_diff: Option<String>,
    /// The port's pick of the draw last taken.
    expect: i32,
    /// The record's frame (for the report).
    pub frame: usize,
    /// Lane pplayer: past the queue, the draws from this stream (the game's `rand()`: newlib's LCG,
    /// `crate::ai::Lcg`) -- a live run's PickVariant, nothing to check against.
    pub live: Option<crate::ai::Lcg>,
    /// (lane pplayer12) The record's plain `rand()` draws of the phase ([`Draws::raw`]).
    pub raw: std::collections::VecDeque<i32>,
    /// (lane combat3) draws taken (queue and stream).
    pub taken: usize,
    /// (lane n5) The console's shared stream as a record prints it ([`Stream`]): each draw from `live` re-seeded first.
    pub stream: Option<std::rc::Rc<std::cell::RefCell<Stream>>>,
    /// (lane n50) The game's stream at the phase's start (a record's phase: `taken` moves it after), for [`Draws::own`].
    pub origin: Option<crate::ai::Lcg>,
}

/// (lane n5) The console's one `rand()` as a record prints it (the port's `PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1`: the
/// stream's state before each draw, then the draw): the draws a body's tick made, in order. The body's own draws
/// ([`Draws::live`]) are each computed from the state the record printed before it -- the shared stream other
/// entities draw from between them -- and the value checked against the record's.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    /// (the state before the draw, the draw)
    pub queue: std::collections::VecDeque<(u64, i32)>,
    /// Draws made from the queue, and those that equal the record's.
    pub made: usize,
    pub same: usize,
    /// Draws made past the queue (none in the record): from the stream as it stood.
    pub past: usize,
    pub first_diff: Option<String>,
    /// (lane n42) The draws come from the stream as it stands (the game's one stream, shared with every other caller);
    /// the queue's states are not taken, its values only checked.
    pub check_only: bool,
}

impl Stream {
    /// The next draw: re-seeded to the record's state (when it has one), drawn, checked.
    pub fn draw(&mut self, l: &mut crate::ai::Lcg) -> i32 {
        let Some((st, v)) = self.queue.pop_front() else {
            self.past += 1;
            if self.first_diff.is_none() {
                self.first_diff = Some("a draw the record does not make".into());
            }
            return l.rand();
        };
        if !self.check_only {
            *l = crate::ai::Lcg(st);
        }
        let r = l.rand();
        self.made += 1;
        if r == v {
            self.same += 1;
        } else if self.first_diff.is_none() {
            self.first_diff = Some(format!("drew {r}, the record {v}"));
        }
        r
    }
}

/// (lane aibody) a queued draw taken by a pick of any kind ([`Draws::any`])
const ANY_KIND: i32 = i32::MIN + 1;

impl Draws {
    /// Lane ai5: every weighted pick drawn from the game's stream `g` (no record to check against).
    pub fn from_stream(g: crate::ai::Lcg) -> Draws {
        Draws { live: Some(g), ..Default::default() }
    }
    /// Lane combat3: the record's draws (`[rand]` values) for weighted picks of `kind`, in order, their
    /// outcome not printed (nothing checked).
    pub fn values(kind: i32, v: &[i32]) -> Draws {
        Draws { queue: v.iter().map(|&r| (kind, r, i32::MIN)).collect(), ..Default::default() }
    }
    /// Lane aibody: the record's PickVariant draws (`[rand]` values at its call) of a phase, their kind and outcome
    /// not printed (an AI SEAL's picks: no `Vb`/`V` bracket is traced for it) -- any kind takes the next.
    pub fn any(v: &[i32]) -> Draws {
        Draws { queue: v.iter().map(|&r| (ANY_KIND, r, i32::MIN)).collect(), ..Default::default() }
    }
    /// The weighted draws of the record's PickVariant calls of a phase.
    pub fn of(vs: &[crate::record::Variant], phase: usize) -> Draws {
        Draws {
            queue: vs
                .iter()
                .filter(|v| v.phase == phase && !v.rand.is_empty())
                .map(|v| (v.kind, v.rand[0], v.result))
                .collect(),
            ..Default::default()
        }
    }
    /// (lane n50) A plain `rand()` of the body's tick the record brackets nowhere (a landing's pain cry's PickSound): the
    /// live stream's next, or in a record's phase the stream at its start (`origin`) moved by the draws taken so far --
    /// either way one more taken. Ok((the stream's state before the draw, the value)).
    pub fn own(&mut self) -> R<(u64, i32)> {
        self.taken += 1;
        if let Some(l) = self.live.as_mut() {
            let v = match &self.stream {
                Some(s) => s.borrow_mut().draw(l),
                None => l.rand(),
            };
            // the state before: the LCG stepped back (A is odd)
            let before = l.0.wrapping_sub(1).wrapping_mul(LCG_A_INV);
            return Ok((before, v));
        }
        let mut g = self.origin.ok_or("a plain rand() of the body's tick: the phase's stream not known")?;
        for _ in 1..self.taken {
            g.rand();
        }
        let before = g.0;
        Ok((before, g.rand()))
    }

    /// (lane pplayer12) A plain `rand()` of the body's tick (HandleLanding's hard pick): the record's (`raw`,
    /// in order), else the live stream's.
    pub fn raw(&mut self) -> R<i32> {
        self.taken += 1;
        if let Some(v) = self.raw.pop_front() {
            return Ok(v);
        }
        let l = self.live.as_mut().ok_or("a plain rand() of the body's tick the record shows no draw for")?;
        Ok(match &self.stream {
            Some(s) => s.borrow_mut().draw(l),
            None => l.rand(),
        })
    }
    fn take(&mut self, kind: i32) -> R<i32> {
        self.taken += 1;
        if std::env::var_os("N67").is_some() {
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let fns: Vec<&str> = bt.lines().filter(|l| !l.trim_start().starts_with("at ")).map(|l| l.trim()).filter(|l| !l.contains("backtrace") ).take(16).collect();
            eprintln!("[n67] take kind {kind} queue {} live {:?} stream {} :: {}", self.queue.len(), self.live.map(|l| l.0), self.stream.is_some(), fns.join(" < "));
        }
        if self.queue.is_empty()
            && let Some(l) = self.live.as_mut()
        {
            self.expect = i32::MIN;
            return Ok(match &self.stream {
                Some(s) => s.borrow_mut().draw(l),
                None => l.rand(),
            });
        }
        let (k, r, e) = self
            .queue
            .pop_front()
            .ok_or("a weighted draw the port's PickVariant did not make")?;
        if k != kind && k != ANY_KIND {
            return Err("a weighted draw of another kind than the port's");
        }
        self.expect = e;
        Ok(r)
    }
    fn check(&mut self, got: i32) {
        if self.expect == i32::MIN {
            return;
        }
        self.made += 1;
        if got == self.expect {
            self.same += 1;
        } else if self.first_diff.is_none() {
            self.first_diff = Some(format!("picked {got}, the port's {}", self.expect));
        }
    }
}

/// dynamics.rdr's values the machine reads, over the constructor's (fts_ovl2statics.cpp): the
/// easing rates `lower_x_accel`, `upper_x_accel`, `lower_z_accel`, `upper_z_accel` (2, 5, 2, 5) and
/// the water's `min_water_factor`, `water_factor_slope` (0.6, 0.066).
pub fn dynamics(files: &mut gamez::files::Files) -> Option<([f32; 4], [f32; 2])> {
    let r = gamez::chars::read_rdr(files, b"dynamics.rdr")?;
    let f = |t: &[u8], d: f32| {
        let mut v = [d];
        gamez::rdr::find_real(&r, t, &mut v);
        v[0]
    };
    Some((
        [
            f(b"lower_x_accel", 2.0),
            f(b"upper_x_accel", 5.0),
            f(b"lower_z_accel", 2.0),
            f(b"upper_z_accel", 5.0),
        ],
        [f(b"min_water_factor", 0.6), f(b"water_factor_slope", 0.066)],
    ))
}

impl Ctx<'_> {
    pub(crate) fn t(&self, name: &str) -> i32 {
        self.types.get(name).copied().unwrap_or(-2)
    }
    pub(crate) fn base(&self, ty: i32) -> i32 {
        self.sets.base_anim(self.set.get(), ty)
    }
    /// `GetScript(type, kind)`; a weighted draw from [`Ctx::picks`].
    pub(crate) fn script(&self, ty: i32, kind: i32) -> R<Option<ScriptRef>> {
        if self.draws.borrow().is_some() && self.sets.weighted(self.set.get(), ty, kind) {
            let mut d = self.draws.borrow_mut();
            let d = d.as_mut().unwrap();
            let s = self.sets.get_script_drawn(self.set.get(), ty, kind, &mut || d.take(kind))?;
            d.check(s.map_or(-1, |s| s.1 as i32));
            return Ok(s.map(|(st, rdr)| ScriptRef {
                arch: st as u8,
                rdr: rdr as u16,
            }));
        }
        if self.sets.weighted(self.set.get(), ty, kind) {
            return self.pick(ty).map(Some);
        }
        Ok(self.sets.get_script(self.set.get(), ty, kind)?.map(|(st, rdr)| ScriptRef {
            arch: st as u8,
            rdr: rdr as u16,
        }))
    }
    fn pick(&self, ty: i32) -> R<ScriptRef> {
        self.picks
            .borrow()
            .iter()
            .find(|p| p.0 as i32 == ty)
            .map(|p| p.1)
            .ok_or("a weighted variant (PickVariant's rand()) the record shows no pick for")
    }
    /// `PickVariant(type, kind)`; a weighted draw from [`Ctx::picks`].
    fn pick_variant(&self, ty: i32, kind: i32) -> R<i32> {
        if self.draws.borrow().is_some() && self.sets.weighted(self.set.get(), ty, kind) {
            let mut d = self.draws.borrow_mut();
            let d = d.as_mut().unwrap();
            let v = self.sets.pick_variant_drawn(self.set.get(), ty, kind, &mut || d.take(kind))?;
            d.check(v);
            return Ok(v);
        }
        if self.sets.weighted(self.set.get(), ty, kind) {
            return Ok(self.pick(ty)?.rdr as i32);
        }
        self.sets.pick_variant(self.set.get(), ty, kind)
    }
    pub(crate) fn common(&self, s: ScriptRef) -> R<&gamez::motion::Common> {
        s.get(self.motion).ok_or("a script the archives lack")
    }
}

/// The world as the machine asks it.
pub trait Env {
    /// `OKToStand(seal, stance)`: room over the hips (PartInSpace and a camera-flagged ray).
    fn ok_to_stand(&mut self, b: &Body, state: i32) -> R<bool>;
    /// `func_0054D620(seal, back, a, h)`: something before or behind the SEAL at its speed.
    fn probe_54d620(&mut self, b: &Body, back: f32, a: f32, h: f32) -> R<bool>;
    /// (lane n50) `func_005B0BB0(seal, 0)`: the kept wall hit `m_1120` let go (the prone's probe met something).
    fn clear_1120(&mut self) {}
    /// `func_005B56C0`: the throttles turned down by the ground's slope (and the water).
    fn slope(&mut self, b: &Body, z: &mut f32, x: &mut f32) -> R<()>;
    /// The posed root's place (`m_root->m_pos`, func_00577EA0's pose of the top blend).
    fn root_pos(&mut self, b: &Body, top: &Blend) -> R<[f32; 3]>;
    /// `m_root->m_pos.y < y` as Tick finds it (the last frame's pose, smoothed: InStateCrouch's run
    /// test before OKToStand).
    fn root_below(&mut self, b: &Body, y: f32) -> R<bool>;
    /// `func_0057F150`: room over the head -- a camera-flagged ray 20 up from 1 over the head, on
    /// the SEAL's axis (lane S8; refused where the env has no rays).
    fn head_room(&mut self, _b: &Body) -> R<bool> {
        Err("func_0057F150 (room over the head: PartInSpace and a camera-flagged ray): not written")
    }
    /// `inv.Apply(v)` with `inv` the body's quaternion with its vector negated (VU0's program at
    /// 0x50): a world velocity into the body's frame (lane S8: a fast landing's velM).
    fn into_body(&mut self, _b: &Body, _v: [f32; 3]) -> R<[f32; 3]> {
        Err("a velocity turned into the body (the quaternion on VU0): not written for this env")
    }
    /// What the world answered (rays cast, rays whose hits differ from a reference's, root tests
    /// taken from a reference): for the reports.
    /// `func_005765F0` (lane S16): the twenty parts' poses saved -- the pose's (nothing without one).
    fn save_overlay_parts(&mut self) -> R<()> {
        Ok(())
    }
    fn stats(&self) -> [usize; 3] {
        [0; 3]
    }
}

const STAND: i32 = 0;
const CROUCH: i32 = 1;
const PRONE: i32 = 2;
/// `STANCE_PRONE` as ClearStack sets `m_desiredStance` (the peek's "none").
const STANCE_NONE: i32 = 2;
pub(crate) const ITEM_RIFLE: i32 = 1;
pub(crate) const ITEM_PISTOL: i32 = 2;

impl Body {
    pub(crate) fn top(&self) -> R<&Blend> {
        self.stack.top().ok_or("an empty stack")
    }
    pub(crate) fn top_mut(&mut self) -> R<&mut Blend> {
        self.stack.top_mut().ok_or("an empty stack")
    }
    fn count(&self) -> usize {
        self.stack.blends.len()
    }

    /// `IsCurrentBlend(type)`: the type, or its base anim, on top.
    pub fn is_current(&self, cx: &Ctx, ty: i32) -> bool {
        let cur = self.curblend as i32;
        ty == cur || cur == cx.base(ty)
    }

    /// (lane hud4) `CZSealBody::GetStance(flag)` (seal_body.cpp, OVL2 0x58A720): `m_state`; asked with
    /// the flag, the top blend's anims say it first unless its flag 0x40 is set -- 17 stand or crouch,
    /// 19 crouch or prone, 25 stand or prone, by its flag 0x20 -- and a crouch with bit 2 of 0x21C
    /// counts as a stand. The kit's TickReticule asks it (the TargetMods' index). An empty stack: the
    /// top blend is not there to ask (refused).
    pub fn get_stance(&self, cx: &Ctx, flag: bool) -> R<i32> {
        let mut state = self.stack.state;
        if flag {
            let top = self.stack.top().ok_or("GetStance(true) over an empty stack")?;
            if top.flags & 0x40 == 0 {
                let b = top.flags & 0x20 != 0;
                if self.is_current(cx, 17) {
                    return Ok(if b { 1 } else { 0 });
                }
                if self.is_current(cx, 19) {
                    return Ok(if b { 2 } else { 1 });
                }
                if self.is_current(cx, 25) {
                    return Ok(if b { 2 } else { 0 });
                }
            }
            if state == 1 && self.bit_21c_2 {
                state = 0;
            }
        }
        Ok(state)
    }

    fn special_sets(&self) -> R<()> {
        if self.animset & 4 != 0 {
            return Err("the 0x44D3F8 anim set (the defuse's IdleSet): not written");
        }
        if self.animset & 8 != 0 {
            return Err("the 0x44D408 anim set: not written");
        }
        if self.animset & 16 != 0 {
            return Err("the 0x44D410 anim set (the turret): not written");
        }
        Ok(())
    }

    /// `func_0058C820(type, item)`: the rifle's base type (the type itself when none).
    pub(crate) fn for_item(&self, cx: &Ctx, ty: i32) -> R<i32> {
        let item = if self.item != 1 && self.item != 2 {
            match self.stack.blends.first() {
                Some(b) if b.anim_type == 1 => ITEM_RIFLE,
                Some(_) => 2,
                None => return Err("an item with no base blend (m_lastitem): not written"),
            }
        } else {
            self.item
        };
        if item != ITEM_RIFLE {
            // the pistol's own where the set marks the type (TypeBit1), else the type
            let mut r = -1;
            if cx.sets.type_bit1(cx.set.get(), ty)? {
                r = cx.sets.pistol_anim(cx.set.get(), ty)?;
            }
            return Ok(if r >= 0 { r } else { ty });
        }
        let b = cx.base(ty);
        Ok(if b >= 0 { b } else { ty })
    }

    /// `func_005B4340(seal, 11)`, the jump's kind (lane S14: `crate::kit`'s `act_ok`, the whole
    /// function -- with kind 11's own tests, which lane S8's skipped: not prone, not in the anim sets
    /// 0x44D408 / 0x44D410).
    fn can_act_11(&self, cx: &Ctx) -> R<bool> {
        self.act_ok(cx, 11)
    }

    /// `func_0054F6E0(seal, 1, 1, 1)`: on a ladder -- by its state, the top blend's, anim 46 or the
    /// three ladder anims 0x3DEF50, 0x3DEF60, 0x3DEF40.
    fn on_ladder(&self, cx: &Ctx) -> R<bool> {
        Ok(self.stack.state == 5
            || self.top()?.state == 5
            || self.is_current(cx, 46)
            || self.is_current(cx, cx.t("EF50"))
            || self.is_current(cx, cx.t("EF60"))
            || self.is_current(cx, cx.t("EF40")))
    }

    /// `func_0057E1B0`: the jump asked (lane S8). Not in the air nor within the last jump's wait, nor
    /// on a slope steeper than max_slope, room over the head, kind 11 allowed, no body carried and out
    /// of states 9 and 10, free to go on, off ladders; with the top blend's flag 0x40, slow (the
    /// speed squared under 225) or on a held hit: the blends cleared to the base and the jump's anim
    /// 0x3DEAE8 pushed in the state, the velocity kept; else anim 8 pushed in state 6 with the
    /// jump's waits and speed (m_1360 0.1, m_135c 0.4, m_1364 = jump_factor * -0.4 * gravity), bits 9
    /// set and 10 cleared, the velocity kept, bit 14 whether a blend came back.
    pub fn jump(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        if self.airborne || !(self.fall.m_135c <= 0.0) {
            return Ok(());
        }
        if self.fall.m_1344_y < self.fall.max_slope_cos {
            return Ok(());
        }
        if !env.head_room(self)? {
            return Ok(());
        }
        if !self.can_act_11(cx)? {
            return Ok(());
        }
        if self.fall.carry || self.stack.state == 9 || self.stack.state == 10 {
            return Ok(());
        }
        if !self.can_go_on(cx)? {
            return Ok(());
        }
        if self.on_ladder(cx)? {
            return Ok(());
        }
        if self.top()?.flags & 64 == 0 {
            return Ok(());
        }
        let v = self.vel_m;
        if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 225.0 || self.fall.held_1090 {
            self.clear_to_base(cx, false)?;
            let st = self.stack.state;
            self.push(cx, cx.t("EAE8"), st, false)?;
            self.fall.m_1350 = self.fall.vel_w;
        } else {
            let pushed = self.push(cx, 8, 6, false)?;
            self.fall.m_1360 = 0.1;
            self.fall.m_135c = 0.4;
            self.fall.m_1364 = self.fall.jump_factor * (-0.4 * self.fall.gravity);
            self.fall.bit9 = true;
            self.fall.bit10 = false;
            self.fall.m_1350 = self.fall.vel_w;
            // (func_00588BC0 answers the top blend when it refuses, null only when PushBlend fails)
            let _ = pushed;
            self.fall.bit14 = true;
        }
        Ok(())
    }

    /// `func_00584B00` (seal_body.cpp, lane pplayer11): whether the SEAL may dive -- not in the 0x3DEF08
    /// anim, carrying nobody, in water no deeper than 2 (ShallowWater), not changing weapons
    /// (IsChangingWeapons(true)), `m_velM` at 30 or more, as func_00589900 allows.
    pub fn dive_may(&self, cx: &Ctx) -> R<bool> {
        if self.is_current(cx, cx.t("EF08")) || self.fall.carry {
            return Ok(false);
        }
        if self.inwater && !(self.waterdepth <= 2.0) {
            return Ok(false);
        }
        if self.is_changing_weapons(cx, true)? {
            return Ok(false);
        }
        let v = self.vel_m;
        if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 900.0 {
            return Ok(false);
        }
        self.can_go_on(cx)
    }

    /// `func_0057E540` (seal_body.cpp, lane pplayer11): the dive -- nothing while the 0x3DEF08 anim
    /// plays; else the blends popped to one (ClearStack(1, true)'s walk), the crouch bit cleared, anim
    /// 26 and the 0x3DEF08 anim pushed in state 2, the body in the air (BodySetState(6): the player's
    /// OnStateChange is CSealCtrl's empty one), m_1350 the level velocity, m_velM 0, m_1360 0.2, m_1364
    /// 0, airborne, bit 9 set and 10 cleared, m_fac the root's height `root_y`, the desired state prone
    /// (func_00588B40's tell: online only).
    pub fn dive(&mut self, cx: &Ctx, root_y: f32) -> R<()> {
        let ef08 = cx.t("EF08");
        if self.is_current(cx, ef08) {
            return Ok(());
        }
        self.clear_stack(cx, 1, true)?;
        self.bit_21c_2 = false;
        self.push(cx, 26, 2, false)?;
        self.push(cx, ef08, 2, false)?;
        self.stack.state = 6;
        let v = self.fall.vel_w;
        self.fall.m_1350 = [v[0], 0.0, v[2]];
        self.vel_m = [0.0; 3];
        self.fall.m_1360 = 0.2;
        self.fall.m_1364 = 0.0;
        self.airborne = true;
        self.fall.bit9 = true;
        self.fall.bit10 = false;
        self.fall.m_fac = root_y;
        self.desired_state = PRONE;
        Ok(())
    }

    /// `func_0059B440`: the fall stepped against the ground's hit (lane S8) -- gravity into m_133c
    /// (0.8 of it under 0x3DEF50: refused), m_alt dropped by it; out of the 0x3DEF08 anim (refused)
    /// and without bit 9 (held: refused), on or under the ground the speed handed back and the SEAL
    /// stood on it at its material's foot offset, and landed when m_1340 is past 0.001 or at the
    /// ground (within the touch distance when it touched) and not rising.
    fn fall_step(&mut self, cx: &Ctx, hit: (f32, Option<f32>), speed: &mut f32, touch: bool) -> R<()> {
        if self.is_current(cx, cx.t("EF50")) {
            return Err("the fall step under 0x3DEF50 (0.8 of gravity): not written");
        }
        let f = &mut self.fall;
        f.m_133c += f.gravity * self.m_2e0;
        f.m_alt -= f.m_133c * self.m_2e0;
        let dist = if touch { f.ground_touch } else { 0.0 };
        if self.is_current(cx, cx.t("EF08")) {
            // (lane pplayer11) the dive's air: once m_1360 has run out, above the touch distance bit 9
            // (unless bit 10); without bit 9 the speed handed in (the larger kept in m_1364 with bit 10),
            // gravity's 98.1 a second more, at the ground, airborne unless asked to touch
            let f = &mut self.fall;
            if !(f.m_1360 <= 0.0) {
                return Ok(());
            }
            if !f.bit10 && !(f.m_alt <= hit.0 + dist) {
                f.bit9 = true;
            }
            if !f.bit9 {
                if f.bit10 && !(*speed <= f.m_1364) {
                    f.m_1364 = *speed;
                }
                f.m_133c = *speed;
                f.m_133c += 9.81f32 * 10.0 * self.m_2e0;
                self.airborne = !touch;
                f.m_alt = hit.0;
            }
            return Ok(());
        }
        let f = &mut self.fall;
        if f.bit9 {
            if f.bit10 {
                self.airborne = false;
                f.m_alt = hit.0;
            }
            return Ok(());
        }
        if f.m_alt <= hit.0 {
            if !(f.m_133c < 0.0) {
                *speed = f.m_133c;
                f.m_133c = 0.0;
            }
            f.m_alt = hit.0 + hit.1.ok_or("a landing on an altitude without a polygon (its material's foot offset)")?;
        }
        if !(f.m_1340 <= 0.001) || (f.m_alt <= hit.0 + dist && !(f.m_133c < 0.0)) {
            // (the ground's normal kept and the polygon's inside flag: the caller's, `stood`)
            self.airborne = false;
            self.stood = true;
        }
        Ok(())
    }

    /// `PostCheckDIDown(m_240, m_244, m_23c)` (OVL2 0x5AF930), lane S8: climbing only the altitude
    /// kept; else the jump's and the fall's waits run down, the SEAL put in the air and stepped
    /// against the ground (`fall_step`), the throttles stopped in the air; a living SEAL in the air
    /// begun on its jump's anim 9 (func_0057E130 / func_0057E050) and its velocity kept; one come
    /// down landed -- the plain landing (HandleLanding) written, the fall anims' and the carries'
    /// refused.
    fn post_check_di_down(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        let climbing = [46, 42, cx.t("ClimbMedium"), 35, cx.t("StepUp"), 45].iter().any(|&t| self.is_current(cx, t));
        if climbing || self.stack.state == 4 {
            if let Some(h) = self.fall.alt_hit {
                self.fall.m_alt = h.0;
            }
            self.airborne = false;
            return Ok(());
        }
        let dt = self.m_2e0;
        let mut speed = self.fall.m_133c;
        let f = &mut self.fall;
        if f.m_135c > 0.0 {
            f.m_135c -= dt;
            if f.m_135c < 0.0 {
                f.m_135c = 0.0;
            }
        }
        if f.m_1360 > 0.0 {
            f.m_1360 -= dt;
            if f.m_1360 <= 0.0 {
                f.m_133c = f.m_1364;
            }
            f.jumped = true;
        }
        let grounded = !self.airborne;
        self.airborne = true;
        self.stood = false;
        if let Some(h) = self.fall.alt_hit
            && !self.is_current(cx, cx.t("ClimbOver"))
        {
            self.fall_step(cx, h, &mut speed, grounded)?;
        }
        if self.airborne {
            self.m_240 = 0.0;
            self.m_244 = 0.0;
            self.m_23c = 0.0;
        }
        let not_in = |b: &Body, names: &[&str], nums: &[i32]| {
            !names.iter().any(|n| b.is_current(cx, cx.t(n))) && !nums.iter().any(|&t| b.is_current(cx, t))
        };
        if self.alive
            && self.airborne
            && !self.fall.carry
            && not_in(self, &["EED0", "EED8", "EEE8", "EEF0", "ClimbOver", "EF50", "EF40", "RifleM203Reload"], &[8, 9])
        {
            if !self.is_current(cx, 9) && !self.is_current(cx, cx.t("EF08")) {
                match self.stack.state {
                    3 | 9 | 10 => return Err("a jump begun from a stance change or a carry (func_0057DFE0): not written"),
                    _ => {
                        // func_0057E130 (offline: func_00589900), func_0057E050: anim 9 pushed in
                        // the state, bits 9 set and 10 cleared, the velocity kept
                        if self.can_go_on(cx)? {
                            let st = self.stack.state;
                            self.push(cx, 9, st, false)?;
                            self.fall.bit9 = true;
                            self.fall.bit10 = false;
                            self.fall.m_1350 = self.fall.vel_w;
                        }
                    }
                }
                self.fall.m_1350 = self.fall.vel_w;
            }
            return Ok(());
        }
        let air = self.airborne;
        if !air && !grounded {
            if self.is_current(cx, cx.t("EED8")) || self.is_current(cx, cx.t("EED0")) {
                return Err("a fall anim's landing (FallLanding): not written");
            }
            if self.stack.state == 9 {
                return Err("a carry's landing: not written");
            }
            if self.stack.state == 10 || self.is_current(cx, cx.t("EEF8")) || self.is_current(cx, cx.t("EF00")) {
                return Ok(());
            }
            for n in ["EED0", "EED8", "EEE8", "EEF0", "EF00", "EEF8"] {
                if self.is_current(cx, cx.t(n)) {
                    return Err("func_00587FE0's anims at a landing: not written");
                }
            }
            if self.is_current(cx, cx.t("EF50")) {
                return Err("the ladder's landing (func_0057F310): not written");
            }
            if self.is_current(cx, cx.t("ClimbOver")) {
                self.pop(cx)?;
                return Ok(());
            }
            if self.is_current(cx, cx.t("EF08")) {
                // (lane pplayer11) func_00580360: the jump flag cleared, the fall's damage at 1.2 times
                // the speed (the player neither invincible nor remote)
                self.fall.jumped = false;
                self.falling_damage(cx, 1.2 * speed)?;
                return Ok(());
            }
            self.fall.m_135c = 0.4;
            if self.stack.state != 8 && self.top()?.state != 8 {
                self.fall.jumped = false;
                if !self.fall.carry {
                    let v = self.fall.vel_w;
                    if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 400.0 {
                        self.clear_stack(cx, 1, true)?;
                    } else {
                        if self.count() > 1 {
                            self.pop(cx)?;
                        }
                        let v = env.into_body(self, self.fall.vel_w)?;
                        self.vel_m = v;
                    }
                }
                self.fall.speed = speed;
                self.handle_landing(cx, speed)?;
            }
        } else if !air && grounded {
            if self.is_current(cx, cx.t("EED8")) || self.is_current(cx, cx.t("EED0")) {
                return Err("a fall anim's landing (FallLanding): not written");
            }
            if self.is_current(cx, cx.t("EF50")) {
                return Err("the ladder's drop's end (0x3DEF60): not written");
            }
        }
        Ok(())
    }

    /// `HandleLanding(speed)` (OVL2 0x5AF590), the landings being open (theMission+0x108 <= 0: taken
    /// as open -- the record's stack after Tick shows it): the damage `falling_damage`s (a SEAL dead after
    /// it graded hurt); over the hard fall rate anim 11 for none or a light one, a hard one's rand() pick of
    /// 0x3DEE00 / 0x3DEDF0 (lane pplayer12: [`Draws::raw`]), a hurt one 0x3DEEE8 in state 8; else a moving
    /// landing keeps the anims with the interpolation at 0.4, a still one anim 10; pushed over the blends
    /// cleared to the base (no carry); the state 0 -- for state 8 also the held part let go (func_005781C0),
    /// a weapon change cut (func_005A5DA0), the ladder and the climb let go and unstunned: what of them this
    /// side keeps (a held part, a change on top, a ladder refused, as `die`'s).
    fn handle_landing(&mut self, cx: &Ctx, speed: f32) -> R<()> {
        let mut sev = self.falling_damage(cx, speed)?;
        if std::env::var_os("LAND_DBG").is_some() {
            eprintln!("[land] speed {speed} sev {sev} land_speed {:?} hard {}", self.fall.land_speed, self.fall.land_hard_fall_rate);
        }
        if !self.alive {
            sev = 3;
        }
        let mut state = 0;
        let anim = if speed > self.fall.land_hard_fall_rate {
            match sev {
                0 | 1 => 11,
                2 => {
                    let r = cx.draws.borrow_mut().as_mut().ok_or("HandleLanding's rand() without a stream")?.raw()?;
                    if 4.656_613e-10f32 * (r as f32) > 0.5 { cx.t("EE00") } else { cx.t("EDF0") }
                }
                _ => {
                    state = 8;
                    cx.t("EEE8")
                }
            }
        } else {
            let v = self.fall.vel_w;
            if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 400.0
                && self.m_244 * self.m_244 + self.m_240 * self.m_240 > cx.slack * cx.slack
            {
                self.stack.interp1 = 0.4;
                self.stack.interp2 = 0.4;
                self.prevx = self.m_244;
                self.prevz = self.m_240;
                -1
            } else {
                10
            }
        };
        if anim == -2 {
            return Err("a landing anim type (0x3DEE00 / 0x3DEDF0 / 0x3DEEE8) not among InitializeAnimNames'");
        }
        if state == 8 && (self.stack.state == 5 || self.stack.state == 4) {
            return Err("a hurt landing on a ladder or a hang (LeaveLadder, func_005B14E0): not written");
        }
        if !self.fall.carry && anim > -1 {
            self.clear_to_base(cx, false)?;
            self.push(cx, anim, state, false)?;
            self.bit_21c_2 = false;
        }
        if state == 8 {
            // func_005781C0 and func_005A5DA0 read the stack the push leaves
            if self.top()?.m_20 {
                return Err("a hurt landing's held part (func_005781C0): not written");
            }
            for t in [53, 54, 55, cx.t("F0E0"), cx.t("F0E8")] {
                if self.is_current(cx, t) {
                    return Err("a hurt landing during a weapon change (func_005A5DA0's cut): not written");
                }
            }
            if self.ov.is_some() || self.overlay {
                return Err("a hurt landing under the blend overlay (func_005A5DA0's cut): not written");
            }
            self.stunned = false;
        }
        self.stack.state = 0;
        Ok(())
    }

    /// `HandleFallingDamage(speed)` (OVL2 0x5AC1F0; lane pplayer11, for func_00580360 and HandleLanding): the grade
    /// by the landing speeds (none in states 8 and 10); the six values cut by the share past the first speed and
    /// UpdateHealth(3, DEATH_FALLING) for every grade -- a death there CEntity::OnDeath's `m_isAlive` cleared at once
    /// (HandleLanding reads it) and, the share above 0, `fall_death` set: func_00547AA0's credit to the player
    /// (lastkiller, HandleKiller) and func_00547A90's kind 253 are the caller's. The sounds and AdrenalineIncr are not
    /// this side's. Without the SEAL's health (`fall_health` None: the record-fed callers) a graded-none landing
    /// passes, any other is refused.
    fn falling_damage(&mut self, cx: &Ctx, speed: f32) -> R<i32> {
        let ls = self.fall.land_speed;
        let st = self.stack.state;
        let none = st == 8 || st == 10;
        let frac = if none || speed <= ls[0] {
            0.0
        } else if speed >= ls[2] {
            1.0
        } else {
            (speed - ls[0]) / (ls[2] - ls[0])
        };
        let sev = if none || speed <= ls[0] {
            0
        } else if speed <= ls[1] {
            1
        } else if speed < ls[2] {
            2
        } else {
            3
        };
        let Some(h) = self.fall_health.as_mut() else {
            if sev == 0 {
                return Ok(0);
            }
            return Err("a landing's damage (HandleFallingDamage) without the SEAL's health");
        };
        let alive = h.alive;
        let old = h.health;
        for i in 0..6 {
            h.ffc[i] -= h.max[i] * frac;
            if h.ffc[i] < 0.0 {
                h.ffc[i] = 0.0;
            }
        }
        crate::damage::update_health(h, 3, crate::damage::DeathType::Falling);
        // (lane n50) SetHealth told the controller (a change, the SEAL still alive): CSealCtrl::OnSetHealth's
        // PlayAiSound(59, 1.0) -- PlayAt's pain arm, one PickSound draw when the cry is a group and m_painWait is 0
        // (`fall_pain`, the caller's from the voices); the draw in its place, before HandleLanding's own rand()
        // ... or, the SEAL killed, CSealCtrl::OnDeath's cry: PlayAiSound(60, 1.0) for every death type but the knife's,
        // CQB's, a head shot's (61) and a ghost's (none) -- a fall's included (the AI's OnDeath has none for it)
        let kind = if h.alive && h.health != old {
            Some(0)
        } else if alive && !h.alive {
            Some(1)
        } else {
            None
        };
        if let Some(k) = kind.filter(|_| std::env::var_os("N50_NO_FALL_PAIN").is_none()) {
            match self.fall_pain {
                Some(d) if d[k] => {
                    let (st, v) = cx.draws.borrow_mut().as_mut().ok_or("a landing's cry (PickSound) without a stream")?.own()?;
                    self.fall_pain_drawn = Some((if k == 0 { 59 } else { 60 }, st, v));
                }
                Some(_) => {}
                None => return Err("a landing's SetHealth: the controller's OnSetHealth / OnDeath (its cry's PickSound) not known"),
            }
        }
        if alive && !h.alive {
            self.alive = false;
            if frac > 0.0 {
                self.fall_death = true;
            }
        }
        Ok(sev)
    }

    /// `func_00589900`: whether the SEAL may go on (offline: the network's bit clear).
    fn can_go_on(&self, cx: &Ctx) -> R<bool> {
        let Some(top) = self.stack.top() else { return Ok(true) };
        if self.stunned {
            return Err("a stunned SEAL's push: not written");
        }
        if self.stack.state != 10 && top.state == 8 {
            let mv = self.is_current(cx, cx.t("EED0")) || self.is_current(cx, cx.t("EED8"));
            if !mv {
                return Ok(false);
            }
        }
        if self.alive && self.is_current(cx, cx.t("EAD8")) {
            return Ok(false);
        }
        Ok(true)
    }

    /// `func_00588BC0(type, state, flag, kind)`: an anim pushed -- the type for the item, the
    /// blends it replaces popped, the push, the base anim kept in `m_curblend`, reversed when asked,
    /// a pistol anim's callback timed. False when refused by the game (nothing pushed).
    pub fn push(&mut self, cx: &Ctx, ty: i32, state: i32, rev: bool) -> R<bool> {
        self.limp = true;
        if !self.can_go_on(cx)? {
            self.limp = false;
            return Ok(false);
        }
        let Some(common) = cx.script(self.for_item(cx, ty)?, 0)? else {
            self.limp = false;
            return Ok(false);
        };
        if cx.common(common)?.blend_overlay {
            // lane S16: the overlay put in the blend's place (`crate::overlay`); SetLimp stays
            self.clear_blend_overlay();
            return self.add_blend_overlay(cx, ty);
        }
        let base = cx.base(ty);
        let base = self.for_item(cx, base)?;
        if std::env::var_os("N67").is_some() {
            eprintln!("[n67] push ty {ty} base {base} weapon {} weighted(w) {} weighted(0) {} set {}", self.weapon_id,
                cx.sets.weighted(cx.set.get(), base, self.weapon_id), cx.sets.weighted(cx.set.get(), base, 0), cx.set.get());
        }
        let script = match cx.script(base, self.weapon_id)? {
            Some(s) => s,
            None => match cx.script(base, 0)? {
                Some(s) => s,
                None => {
                    self.limp = false;
                    return Ok(false);
                }
            },
        };
        let cqb = [
            cx.t("CQB"),
            cx.t("PistolCQB"),
            cx.t("CQBVictimFallBackwards"),
            cx.t("CQBVictimFallForwards"),
        ];
        if self.stack.top().is_some() && cqb.iter().any(|&t| self.is_current(cx, t)) && cqb.contains(&base) {
            self.limp = false;
            return Ok(false);
        }
        match base {
            18 | 26 | 34 => self.clear_stack(cx, 1, true)?,
            17 | 25 => self.clear_stack(cx, if rev { 1 } else { 2 }, true)?,
            19 => self.clear_stack(cx, 2, true)?,
            35 | 36 => self.clear_stack(cx, 1, true)?,
            33 => self.clear_stack(cx, 2, true)?,
            _ if base == cx.t("EF50") || base == cx.t("EF60") => self.clear_stack(cx, 1, true)?,
            _ if base == cx.t("StepUp") || base == 42 || base == cx.t("ClimbMedium") => {
                if self.stack.state == 0 {
                    self.clear_stack(cx, 1, true)?
                } else {
                    self.clear_stack(cx, 2, true)?;
                    self.desired_state = 1;
                }
            }
            _ if base == cx.t("EF00") || base == cx.t("EEF8") => self.clear_stack(cx, 1, true)?,
            _ => {}
        }
        self.stack.push(cx.motion, script, base as i16, state)?;
        let top = self.top()?.anim_type as i32;
        self.curblend = cx.base(top) as i16;
        if rev {
            self.top_mut()?.reverse_dir();
        }
        if self.is_current(cx, cx.t("EF50")) {
            self.stack.state = 5;
        } else if self.is_current(cx, cx.t("EEF0")) || self.is_current(cx, cx.t("EEE8")) {
            // (lane pplayer12) m_root->SetActive(false): the parts' (SmoothAnims skips it)
            self.stack.log.0.push(crate::blend::PartEv::RootInactive);
        } else {
            let cb = [(53, 0.72), (54, 0.82), (55, 0.62)];
            for (t, at) in cb {
                if self.is_current(cx, t) {
                    self.top_mut()?.callback = Some(blend::Callback {
                        func: if rev { 1 } else { 2 },
                        tfrac: at,
                    });
                    return Ok(true);
                }
            }
            // (lane S18: 0x3DF0E0 and 0x3DF108 take the rifle -- func_005A7520 backwards, else
            // func_005A73C0 --, 0x3DF0E8 and 0x3DF110 the pistol -- ParentPistolToRHandCallback
            // backwards, else ParentPistolToRThighAsGearCallback)
            for (n, at, rifle) in [("F0E0", 0.27f32, true), ("F0E8", 0.13, false), ("F108", 0.5, true), ("F110", 0.4, false)] {
                if self.is_current(cx, cx.t(n)) {
                    self.top_mut()?.callback = Some(blend::Callback {
                        func: match (rifle, rev) {
                            (true, true) => 3,
                            (true, false) => 4,
                            (false, true) => 2,
                            (false, false) => 1,
                        },
                        tfrac: at,
                    });
                    return Ok(true);
                }
            }
        }
        Ok(true)
    }

    /// `CZSealBody::PopBlend()`: the body's pop -- the stack's, the new top's base anim and its
    /// representative's variant looked up again; a climb's, ladder's or fall's end refused.
    fn pop(&mut self, cx: &Ctx) -> R<bool> {
        let anim = self.curblend as i32;
        let top = self.top()?;
        if top.m_20 {
            return Err("a climb blend's pop (func_005781C0): not written");
        }
        let climbing = self.is_current(cx, cx.t("EEE8")) || self.is_current(cx, cx.t("EEF0"));
        if climbing && !self.alive {
            self.top_mut()?.state = 8;
        }
        if !self.stack.pop(cx.motion)? {
            self.curblend = -1;
            return Ok(false);
        }
        let b = self.top()?;
        let (ty, st) = (b.anim_type as i32, b.state as i32);
        self.curblend = cx.base(ty) as i16;
        if st == 3 {
            self.stack.state = 3;
        }
        let rep = &self.top()?.anims[0];
        let current = rep.script.map_or(-1, |s| s.rdr as i32);
        if std::env::var_os("N67").is_some() {
            eprintln!("[n67] pop uncovered ty {} rep id {} weapon {} weighted {} draws {} set {}", ty, rep.id, self.weapon_id,
                cx.sets.weighted(cx.set.get(), rep.id as i32, self.weapon_id), cx.draws.borrow().is_some(), cx.set.get());
        }
        match cx.pick_variant(rep.id as i32, self.weapon_id) {
            Ok(variant) => {
                if current != variant && variant >= 0 {
                    let s = cx.script(rep.id as i32, self.weapon_id)?;
                    self.top_mut()?.anims[0].script = s;
                }
            }
            // a weighted draw the record shows no outcome of (the blend popped again within the
            // phase: ClearStack's walk down): the script left unknown -- any later read refuses
            Err(_) if cx.draws.borrow().is_none() && cx.sets.weighted(cx.set.get(), rep.id as i32, self.weapon_id) => {
                self.top_mut()?.anims[0].script = None
            }
            Err(e) => return Err(e),
        }
        let special = [
            cx.t("ClimbOver"),
            46,
            44,
            cx.t("EF40"),
            42,
            cx.t("ClimbMedium"),
            35,
            cx.t("StepUp"),
            cx.t("EAE0"),
            cx.t("EEE8"),
            cx.t("EEF0"),
            cx.t("EF60"),
            cx.t("EF50"),
        ];
        if anim == cx.t("EEE8") && !self.alive {
            // (lane pplayer12) the hurt landing's end on a dead SEAL: popped down to one blend (twelve at most), that
            // one's control cleared and the stance asked prone; BodySetState(8)
            let mut n = 12;
            while self.count() > 1 && n > 0 {
                self.pop(cx)?;
                n -= 1;
            }
            if n > 0 {
                self.top_mut()?.ctrl = 0;
                self.desired_stance = 2;
            }
            self.stack.state = 8;
            return Ok(true);
        }
        if special.contains(&anim) {
            return Err("the pop of a climb's, ladder's, fall's or the 180's blend: not written");
        }
        Ok(true)
    }

    /// Lane combat3: `func_005A2490(type)`, a death by an anim type (seal_env.cpp, OVL2 0x5A2490): the top
    /// blend's held part let go (func_005781C0: none on a blend the machine pushes -- `m_20` is no
    /// anim's here), a weapon change cut short (func_005A5DA0: refused when one is on -- a change's blend on
    /// top or the overlay), off the ladder (refused on one), unstunned, the blends cleared to the base, the
    /// anim pushed dead (state 8; the push's kind 13 is the network's) and HangDeathCallback: the
    /// representative anim's `DropWeapon` (`m_34`) below 1 hangs func_005A2680 there (code 5: the kit
    /// dropped, func_005A0040). A refused push hangs it on the top as it stands, as the game's does. The
    /// network's tell (func_00588AB0's event 14) is the online path's.
    pub fn die(&mut self, cx: &Ctx, ty: i32) -> R<()> {
        for t in [53, 54, 55, cx.t("F0E0"), cx.t("F0E8")] {
            if self.stack.top().is_some() && self.is_current(cx, t) {
                return Err("a death during a weapon change (func_005A5DA0's cut): not written");
            }
        }
        if self.ov.is_some() || self.overlay {
            return Err("a death under the blend overlay (func_005A5DA0's cut): not written");
        }
        if self.stack.state == 5 || self.stack.state == 4 {
            return Err("a death on a ladder or a hang (func_0059D750, func_005B14E0): not written");
        }
        self.stunned = false;
        self.clear_to_base(cx, false)?;
        self.push(cx, ty, 8, false)?;
        let s = self.top()?.rep().script.ok_or("the death's blend has no script")?;
        let t = cx.common(s)?.tune.drop_weapon;
        if t < 1.0 {
            self.top_mut()?.callback = Some(blend::Callback { func: 5, tfrac: t });
        }
        Ok(())
    }

    /// Lane combat3: FindRandomDamageAnim's stance (seal_env.cpp): GetStance(false) -- stand, crouch, prone kept,
    /// any other refused (idle/carry stand, dead and the rest func_0057DBB0's: not written); a stance change's blend
    /// (17, 19, 25) by its fraction (lane pplayer17); `m_desiredState` set to it (the SEAL not idle or carrying).
    /// Stunned refused.
    pub fn damage_stance(&mut self, cx: &Ctx) -> R<usize> {
        let st = self.get_stance(cx, false)?;
        if !(0..3).contains(&st) {
            return Err("FindRandomDamageAnim's stance other than stand, crouch, prone: not written");
        }
        let mut st = st;
        // (lane pplayer17) a stance change's blend (17, 19, 25: IsCurrentBlend): the top blend's fraction against a
        // half -- forward (flag 0x20 clear) under 0.5, or backward over it -- takes the stance the anim names for that
        // end (17 stand / crouch back, 19 crouch / prone back, 25 stand / prone back); else GetStance's kept
        if [17, 19, 25].iter().any(|&t| self.is_current(cx, t)) {
            let top = self.top()?;
            let back = top.flags & 0x20 != 0;
            let late = if back { top.tfrac > 0.5 } else { top.tfrac < 0.5 };
            if late {
                if self.is_current(cx, 17) {
                    st = if back { CROUCH } else { STAND };
                }
                if self.is_current(cx, 19) {
                    st = if back { PRONE } else { CROUCH };
                }
                if self.is_current(cx, 25) {
                    st = if back { PRONE } else { STAND };
                }
            }
        }
        if self.stunned {
            return Err("FindRandomDamageAnim stunned: not written");
        }
        if !(7..=10).contains(&self.stack.state) {
            self.desired_state = st;
        }
        Ok(st as usize)
    }

    /// Lane combat3: WeaponHitAnim (OVL2 0x5A2690) on a living SEAL with a damage anim (`ty` != -1, not a death):
    /// nothing in the fall's anims (0x3DEED0/D8), the carry's, the hang's or a weapon change's, nor on a ladder, a
    /// carry state or a special set; under a looping top only from the base stances (1, 18, 26); else func_005A2390 --
    /// ClearToBase, the anim pushed in the body's state, the blend's bits 4 and 2. A carry, a dead top on a living SEAL
    /// and `m_eb8` (a held entity, not traced) refused. True when pushed.
    /// (lane n50) `WeaponHitAnim(-1, ..)` on a dead body past its FindRandomDeathAnim pick (seal_env.cpp, OVL2 0x5A2690:
    /// the caller's draw): Ok(None) where it returns -- `m_state` already 8 (the corpse settled), m_state 9 or 10 with the
    /// death on top, the stun's or the hang's anims, 0x3DEDB0/B8, or the top blend's fraction outside [0.05, 0.35], or
    /// `m_14d0` (`twitches`) at 3 -- else Ok(Some(low)): the corpse's twitch, func_005A0950(3, prone) when the root part
    /// stands below 5 (`low`), FindRandomDeathAnim(3) when that is none, then func_005A2490's push (`die`) and m_14d0++ --
    /// the caller's. Refused: func_00588030's anims (the top's state set 8), a carry's (DropBody), the top not dead
    /// (state 8's own arm). Offline: data_0045A0C1 clear.
    pub fn corpse_twitch(&self, cx: &Ctx) -> R<Option<bool>> {
        if self.alive {
            return Err("WeaponHitAnim's corpse arm asked of a living SEAL");
        }
        let tt = |n: &str| match cx.t(n) {
            -2 => Err("an anim type static WeaponHitAnim tests not among InitializeAnimNames'"),
            t => Ok(t),
        };
        if self.is_current(cx, tt("EED0")?) || self.is_current(cx, tt("EED8")?) {
            return Err("WeaponHitAnim on a dead body in func_00588030's anims (the top's state set 8): not written");
        }
        let st = self.stack.state;
        if st == 8 {
            return Ok(None);
        }
        let top = self.top()?;
        let dead_top = top.state == 8;
        if st == 9 {
            if dead_top {
                return Ok(None);
            }
            return Err("WeaponHitAnim on a dead body in m_state 9 (DropBody): not written");
        }
        for n in ["EE08", "EE20", "EE48"] {
            if self.is_current(cx, tt(n)?) {
                return Err("WeaponHitAnim on a dead body in a carry's anims (DropBody / DetachBody): not written");
            }
        }
        if self.is_current(cx, tt("EE40")?) {
            if self.fall.carry {
                return Err("WeaponHitAnim on a dead stunned body with a carry (DropBody): not written");
            }
            return Ok(None);
        }
        if st == 10 || ["EE18", "EE30", "EE38"].iter().map(|n| tt(n)).collect::<R<Vec<i32>>>()?.into_iter().any(|t| self.is_current(cx, t)) {
            return Ok(None);
        }
        if !dead_top {
            return Err("WeaponHitAnim on a dead body whose top is not the death (state 8's re-pick): not written");
        }
        if self.is_current(cx, tt("EDB0")?) || self.is_current(cx, tt("EDB8")?) {
            return Ok(None);
        }
        let t = top.tfrac;
        if !(t <= 0.35) || t < 0.05 || self.twitches >= 3 {
            return Ok(None);
        }
        let root = self.root_prev.ok_or("WeaponHitAnim's corpse twitch: the root part's place (GetRootPart) not posed")?;
        Ok(Some(root[1] < 5.0))
    }

    pub fn flinch(&mut self, cx: &Ctx, ty: i32) -> R<bool> {
        if !self.alive || ty == -1 {
            return Err("WeaponHitAnim's flinch asked of a dead SEAL or with no anim");
        }
        let tt = |n: &str| match cx.t(n) {
            -2 => Err("an anim type static WeaponHitAnim tests not among InitializeAnimNames'"),
            t => Ok(t),
        };
        if self.fall.carry {
            return Err("WeaponHitAnim with a carry (the homing let go): not written");
        }
        if self.is_current(cx, tt("EED0")?) || self.is_current(cx, tt("EED8")?) {
            return Ok(false);
        }
        let st = self.stack.state;
        for n in ["EE08", "EE20", "EE48", "EE40", "EE18", "EE30", "EE38"] {
            if self.is_current(cx, tt(n)?) {
                return Ok(false);
            }
        }
        if st == 9 || st == 10 {
            return Ok(false);
        }
        if self.top()?.state == 8 {
            return Err("a living SEAL's dead top blend hit (the twitch window): not written");
        }
        if self.is_changing_weapons(cx, true)? {
            return Ok(false);
        }
        for n in ["EDF0", "EDF8", "EE00"] {
            if self.is_current(cx, tt(n)?) {
                return Ok(false);
            }
        }
        if st == 5 || st == 9 || self.animset & (4 | 16) != 0 {
            // (0x44D400 is not among the k line's sets: 4 is 0x44D3F8 -- refused below if met)
            if self.animset & 4 != 0 {
                return Err("WeaponHitAnim under the 0x44D3F8 set (the test is 0x44D400's): not written");
            }
            return Ok(false);
        }
        if self.top()?.flags & blend::flag::LOOPED != 0 && !(self.is_current(cx, 1) || self.is_current(cx, 18) || self.is_current(cx, 26)) {
            return Ok(false);
        }
        // func_005A2390
        if self.stack.state == 8 {
            return Ok(false);
        }
        self.clear_to_base(cx, false)?;
        if !self.push(cx, ty, self.stack.state, false)? {
            // (a refused push hands the old top back: its bits set all the same)
            return Err("func_005A2390's push refused (the old top's bits set): not written");
        }
        self.top_mut()?.flags |= 4 | 2;
        Ok(true)
    }

    /// (lane n5) `func_005A2390(type)` alone (seal_env.cpp, OVL2 0x5A2390): the damage anim a Push Blend of kind 15
    /// brings (func_005880E0) -- nothing for a dead SEAL, a dead top blend or the body dead; else ClearToBase, the anim
    /// pushed in the body's state (kind 13: the network's), the blend's bits 4 and 2. `m_eb8` (a held entity: the
    /// game answers 0 with one) is not kept on the body: the caller's (a remote SEAL never holds one in the records).
    /// The network's tell (func_00588AB0's event 15) is for a SEAL this console plays.
    pub fn damage_push(&mut self, cx: &Ctx, ty: i32) -> R<bool> {
        if !self.alive || self.top()?.state == 8 || self.stack.state == 8 {
            return Ok(false);
        }
        self.clear_to_base(cx, false)?;
        if !self.push(cx, ty, self.stack.state, false)? {
            return Err("func_005A2390's push refused (the old top's bits set): not written");
        }
        self.top_mut()?.flags |= 4 | 2;
        Ok(true)
    }

    /// (lane aibody15) func_00571150's body side (seal_ai.cpp, OVL2 0x571150) after the AI's word is forgotten: the state 11
    /// (stateDone) the SEAL's own GetStance(true); never while in the fall's anims (0x3DEED0/D8), on a ladder
    /// (func_0054F6E0(1, 1, 1)), dead, for none, or with the anim already the top blend's (func_005712F0 over a word just
    /// made none: the top alone); the CQB falls (76, 79, 80: the SEAL killed, DEATH_CQB) refused; any other -- ClearToBase,
    /// the anim pushed in the state (func_00588BC0(anim, state, 0, 0)) -- answers true whether the push took it or not.
    pub fn ai_anim(&mut self, cx: &Ctx, anim: i32, state: i32) -> R<bool> {
        let state = if state == 11 { self.get_stance(cx, true)? } else { state };
        let held = self.is_current(cx, cx.t("EED0")) || self.is_current(cx, cx.t("EED8"));
        let top = self.on_ladder(cx)?;
        if !self.alive || top || held || anim == -1 {
            return Ok(false);
        }
        if self.top().ok().is_some_and(|b| b.anim_type as i32 == anim) {
            return Ok(false);
        }
        if matches!(anim, 76 | 79 | 80) {
            return Err("func_00571150: a CQB fall (76, 79, 80: the SEAL killed, DEATH_CQB) not written");
        }
        self.clear_to_base(cx, false)?;
        self.push(cx, anim, state, false)?;
        Ok(true)
    }

    /// `ClearStack(count, prone)`: popped down to `count`, twelve at most; the top's control
    /// cleared and the peek's stance none.
    fn clear_stack(&mut self, cx: &Ctx, count: usize, prone: bool) -> R<()> {
        let mut n = 12;
        if std::env::var_os("N67").is_some() {
            eprintln!("[n67] clear_stack({count}) from {:?}", self.stack.blends.iter().map(|b| b.anim_type).collect::<Vec<_>>());
        }
        while self.count() > count && n > 0 {
            self.pop(cx)?;
            n -= 1;
        }
        if n <= 0 {
            return Ok(());
        }
        if prone {
            if let Some(t) = self.stack.top_mut() {
                t.ctrl = 0;
            }
            self.desired_stance = STANCE_NONE;
        }
        Ok(())
    }

    /// (lane aibody20) func_0058C4B0's `BindAnimSet(set, 1, stateStand, false)` (seal_cfg.cpp, OVL2 0x58C350): nothing
    /// for the set already bound; else (a carried body refused: DetachBody not written) ClearBlendOverlay, ClearStack(0,
    /// true) -- every blend popped (PopBlend's tail on each: PickVariant, the climb's), the old set kept as
    /// `m_default_animset`, the set bound (`cx`'s cells: the rest of the frame reads it -- SetMaxMotion's speeds are the
    /// set's move blends), `m_weapon_id` 0, func_00588BC0's push of type 1 in state 0 (the item's type: an unarmed
    /// SEAL in pistol mode takes the set's pistol stand), SetRepresentativeWt(1), `m_desiredState` 0, SaveParts.
    /// `keep` CTSetAnimSet's flag 4 (`m_530 = m_animset`). The k line's animset word recomputed (the default, m_530,
    /// and the three sets named at AnimSet::Load: "defusebomb", "launcher", "turret anim set"). True when bound.
    pub fn bind_anim_set(&mut self, cx: &Ctx, set: usize, keep: bool) -> R<bool> {
        let old = cx.set.get();
        if set != old {
            if self.fall.carry {
                return Err("BindAnimSet on a carrying SEAL (DetachBody, ClearToBase on both): not written");
            }
            self.clear_blend_overlay();
            self.clear_stack(cx, 0, true)?;
            if !self.stack.blends.is_empty() {
                return Err("BindAnimSet's ClearStack(0) left a blend (its twelve pops ran out)");
            }
            self.set_default = Some(old);
            cx.set.set(set);
            self.bound_set = Some(set);
            cx.moves.set(cx.sets.move_blends(set, cx.motion, cx.t("CrouchStrafeLeft")));
            self.weapon_id = 0;
            if !self.push(cx, 1, 0, false)? {
                return Err("BindAnimSet's push of type 1 refused (the game reads its top blend after)");
            }
            self.top_mut()?.anims[0].wt = 1.0;
            self.desired_state = 0;
            self.stack.note_save();
        }
        if keep {
            self.set_530 = Some(set);
        }
        let (Some(d), Some(m530)) = (self.set_default, self.set_530) else {
            return Err("BindAnimSet: the body's m_530 / m_default_animset not known");
        };
        let named = |n: &[u8]| cx.sets.find(n) == Some(set);
        self.animset = (set == d) as u32
            | ((set == m530) as u32) << 1
            | (named(b"defusebomb anim set") as u32) << 2
            | (named(b"launcher anim set") as u32) << 3
            | (named(b"turret anim set") as u32) << 4;
        Ok(set != old)
    }

    /// `ClearToBase(pop)`: popped down to the base stance's (1, 18 or 26), one more when asked.
    pub fn clear_to_base(&mut self, cx: &Ctx, pop: bool) -> R<()> {
        let mut n = 12;
        while self.count() > 1 && n > 0 {
            if self.is_current(cx, 1) || self.is_current(cx, 18) || self.is_current(cx, 26) {
                break;
            }
            self.pop(cx)?;
            n -= 1;
        }
        if n <= 0 {
            return Ok(());
        }
        if pop && self.count() > 1 {
            self.pop(cx)?;
        }
        self.top_mut()?.ctrl = 0;
        self.desired_stance = STANCE_NONE;
        Ok(())
    }

    fn set_rep_wt(&mut self, w: f32) -> R<()> {
        self.top_mut()?.anims[0].wt = w;
        Ok(())
    }
    fn set_rep_playback(&mut self, cx: &Ctx, rate: f32) -> R<()> {
        let s = self.top()?.anims[0].script.ok_or("no script")?;
        let c = cx.common(s)?;
        self.top_mut()?.anims[0].set_playback(c, rate);
        Ok(())
    }

    // ---- the stances (PreTick's UpdateStance and the handlers' changes)

    /// `func_005857E0`: whether the SEAL can crouch.
    fn can_crouch(&self, cx: &Ctx) -> bool {
        if self.animset & 8 != 0 {
            return true;
        }
        if cx.sets.anim_id(cx.set.get(), 18) < 0 || cx.sets.anim_id(cx.set.get(), 84) < 0 {
            return false;
        }
        !(self.inwater && !(self.waterdepth <= 8.5))
    }
    /// `func_00584C10`.
    fn can_prone(&self) -> bool {
        !(self.inwater && !(self.waterdepth <= 2.0))
    }

    /// `StandN` / `Stand(n)`: unless standing, popped to one and Stand_0 from the stance.
    fn stand(&mut self, cx: &Ctx, n: i32) -> R<()> {
        let stance = self.stack.state;
        let b = self.top()?;
        if stance == 0 || b.state == 0 {
            return Ok(());
        }
        let t = b.tfrac;
        self.clear_stack(cx, 1, true)?;
        self.stand_0(cx, stance, n, t)
    }

    /// `Stand_0(stance, n, t)`.
    fn stand_0(&mut self, cx: &Ctx, stance: i32, n: i32, t: f32) -> R<()> {
        match stance {
            1 => {
                let v = self.vel_m;
                if v[0] * v[0] + v[1] * v[1] + v[2] * v[2] > 100.0 {
                    if self.push(cx, 2, 0, false)? {
                        self.top_mut()?.tfrac = t;
                    } else {
                        return Err("Stand_0's push refused (the game writes the old top's fraction)");
                    }
                    self.stack.state = 0;
                } else {
                    self.push(cx, 17, 0, true)?;
                }
                self.bit_21c_2 = false;
            }
            2 => {
                if !self.push(cx, cx.t("Stand2Prone"), 0, true)? {
                    return Err("Stand_0's push refused (the game clears the old top's bit)");
                }
                self.top_mut()?.anims[0].bit1 = false;
            }
            4 => {
                let _ = n;
                return Err("a stand from a hang: not written");
            }
            7 => {
                self.push(cx, 1, 0, false)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// `Crouch()`.
    fn crouch(&mut self, cx: &Ctx) -> R<()> {
        if !self.can_crouch(cx) {
            self.desired_state = STAND;
            self.stance_changed = true;
            return self.stand(cx, 1);
        }
        let stance = self.stack.state;
        let b = self.top()?;
        if stance == 1 || b.state == 1 {
            return Ok(());
        }
        let t = b.tfrac;
        self.clear_stack(cx, 1, true)?;
        self.crouch_0(cx, stance, t)
    }

    /// `Crouch_0(stance, t)`.
    fn crouch_0(&mut self, cx: &Ctx, stance: i32, t: f32) -> R<()> {
        match stance {
            2 => {
                self.push(cx, 18, 1, false)?;
                self.push(cx, 19, 1, true)?;
            }
            0 => {
                self.push(cx, 18, 1, false)?;
                let v = self.vel_m;
                let d = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
                if d > 400.0 || d > 100.0 {
                    let ty = if d > 400.0 { 2 } else { 20 };
                    if !self.push(cx, ty, 1, false)? {
                        return Err("Crouch_0's push refused (the game writes the old top's fraction)");
                    }
                    self.top_mut()?.tfrac = t;
                    self.stack.state = 1;
                    self.stack.interp1 = 0.0;
                    self.stack.interp2 = 0.0;
                } else {
                    self.push(cx, 17, 1, false)?;
                }
            }
            4 => return Err("a crouch from a hang: not written"),
            _ => {}
        }
        Ok(())
    }

    /// `Prone()`.
    fn prone(&mut self, cx: &Ctx) -> R<()> {
        if !self.can_prone() {
            self.desired_state = CROUCH;
            self.stance_changed = true;
            return self.crouch(cx);
        }
        let stance = self.stack.state;
        let b = self.top()?;
        if stance == 2 || b.state == 2 {
            return Ok(());
        }
        self.clear_stack(cx, 1, true)?;
        self.prone_0(cx, stance)
    }

    /// `Prone_0(stance)`.
    fn prone_0(&mut self, cx: &Ctx, stance: i32) -> R<()> {
        match stance {
            1 => {
                self.push(cx, 26, 2, false)?;
                self.push(cx, 19, 2, false)?;
            }
            0 => {
                self.push(cx, 26, 2, false)?;
                self.push(cx, 25, 2, false)?;
            }
            4 => return Err("prone from a hang: not written"),
            _ => {}
        }
        self.last_foot = 2;
        Ok(())
    }

    /// `func_00552EC0`: whether the SEAL may take the state now (a player's: never remote).
    fn may_take(&mut self, cx: &Ctx, env: &mut dyn Env, state: i32) -> R<bool> {
        let top = self.top()?;
        if top.flags & flag::LOOPED == 0 && !(self.is_current(cx, 17) || self.is_current(cx, 19) || self.is_current(cx, 25)) {
            return Ok(false);
        }
        if top.homing {
            // func_00579EA0: a carry with a homing top
            return Err("a carried body's homing: not written");
        }
        if self.stack.state == 7 {
            return Ok(false);
        }
        match state {
            STAND => {
                if self.is_current(cx, 19) {
                    return Ok(false);
                }
                if self.stack.state == CROUCH || self.stack.state == PRONE {
                    if env.ok_to_stand(self, STAND)? {
                        return Ok(true);
                    }
                    self.desired_state = self.stack.state;
                }
            }
            CROUCH => {
                if self.is_current(cx, 25) {
                    return Ok(false);
                }
                if self.stack.state == STAND || self.stack.state == PRONE {
                    let (x, z) = (self.firepos[0], self.firepos[2]);
                    let len = (x * x + 0.0 * 0.0 + z * z).sqrt();
                    let back = if self.stack.state == PRONE { 0.5 + len } else { 1.2 * len };
                    if env.probe_54d620(self, back, 7.0, 1.2 * cx.step_height)? {
                        return Ok(false);
                    }
                }
                if !self.can_crouch(cx) {
                    return Ok(false);
                }
                if self.stack.state == STAND {
                    return Ok(true);
                }
                if self.stack.state == PRONE {
                    if env.ok_to_stand(self, CROUCH)? {
                        return Ok(true);
                    }
                    self.desired_state = self.stack.state;
                }
            }
            PRONE => {
                if self.is_current(cx, 17) {
                    return Ok(false);
                }
                if self.stack.state != PRONE && env.probe_54d620(self, 11.2, 8.0, 0.5 * cx.step_height)? {
                    // func_005B0BB0(seal, 0): m_1120 let go
                    env.clear_1120();
                    return Ok(false);
                }
                if !self.can_prone() {
                    return Ok(false);
                }
                if self.stack.state == STAND || self.stack.state == CROUCH {
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    /// `UpdateStance()` (PreTick; seal.cpp 0x552D60). (lane n50) Prone for an AI SEAL (IsAi) that func_00584B00 allows
    /// is func_0057E540's dive in place of Prone (p11-dive-hf 1655: bravo2's prone ask at a run, anim 0x3DEF08 and its
    /// velocity kept); its inputs (`dive_in`) not handed in: refused. Control N50_NO_AI_DIVE=1: Prone, as before.
    pub fn update_stance(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        let want = self.desired_state;
        if !self.may_take(cx, env, want)? {
            return Ok(());
        }
        match want {
            STAND => {
                self.stance_changed = true;
                self.stand(cx, 1)?;
                self.stack.state = STAND;
            }
            CROUCH => {
                self.stance_changed = true;
                self.crouch(cx)?;
                self.stack.state = CROUCH;
            }
            PRONE => {
                self.stance_changed = true;
                if self.ai.0 && std::env::var_os("N50_NO_AI_DIVE").is_none() && self.dive_may(cx)? {
                    let (vel_w, root_y) = self.dive_in.0.ok_or("UpdateStance's AI dive: m_velW / the root not handed in")?;
                    self.fall.vel_w = vel_w;
                    self.dive(cx, root_y.ok_or("the AI dive's m_fac: no posed root")?)?;
                } else {
                    self.prone(cx)?;
                }
                self.stack.state = PRONE;
            }
            _ => {}
        }
        Ok(())
    }

    /// `func_0057D810` (lane S26): the peek undone or begun. In state 3, once the top blend is done
    /// forward (flag 0x10, not reversed), a side's peek anims popped when the other side or none is
    /// asked (the state told 3 again) and the top's control cleared; out of it, a side asked
    /// (`m_desiredStance` -1 left, 1 right; 2 none) pushes the side's anim reversed in the base state
    /// and again in state 3 (its control 1) -- 31 / 32 crouched, 0x3DEB00 / 0x3DEB08 prone, 29 / 30
    /// standing --, 0x3DEAE8's blend first cleared to the base. The controller's OnStateChange is
    /// CSealCtrl's empty one (the AI's override is not the player's).
    pub fn peek_step(&mut self, cx: &Ctx) -> R<()> {
        let (eb00, eb08) = (cx.t("EB00"), cx.t("EB08"));
        if self.stack.state == 3 {
            let top = self.top()?;
            let anim = top.anim_type as i32;
            let done = top.flags & flag::F10 != 0 && top.flags & flag::REVERSE == 0;
            if done || crate::peek::control() == 4 {
                let s = self.desired_stance;
                if s == STANCE_NONE
                    || (s == -1 && anim != 31 && anim != 29 && anim != eb00)
                    || (s == 1 && anim != 32 && anim != 30 && anim != eb08)
                {
                    if (29..=32).contains(&anim) || anim == eb00 || anim == eb08 {
                        if !self.pop(cx)? {
                            return Err("the peek's pop emptied the stack (the game reads the null top)");
                        }
                        self.stack.state = 3;
                    }
                    self.top_mut()?.ctrl = 0;
                }
            }
            return Ok(());
        }
        if self.desired_stance == STANCE_NONE {
            return Ok(());
        }
        self.last_foot = 2;
        if self.is_current(cx, cx.t("EAE8")) {
            self.clear_to_base(cx, false)?;
        }
        let side = self.desired_stance;
        if side == -1 || side == 1 {
            let (crouch, prone, stand) = if side == -1 { (31, eb00, 29) } else { (32, eb08, 30) };
            let (ty, st) = match self.stack.state {
                1 => (crouch, 1),
                2 => (prone, 2),
                _ => (stand, 0),
            };
            if ty < 0 {
                return Err("a prone peek's anim (0x3DEB00 / 0x3DEB08) the sets do not name");
            }
            let rev = crate::peek::control() != 3;
            if !self.push(cx, ty, st, rev)? || !self.push(cx, ty, 3, false)? {
                return Err("the peek's push refused (the game reads the null blend)");
            }
            self.stack.state = 3;
            self.top_mut()?.ctrl = 1;
        }
        self.stack.state = 3;
        self.peeks_begun += 1;
        Ok(())
    }

    // ---- Tick's anim step

    /// `CanInterrupt()`.
    pub(crate) fn can_interrupt(&self, cx: &Ctx) -> R<bool> {
        let top = self.top()?;
        if top.is_done(cx.motion, self.m_2e0)? {
            return Ok(false);
        }
        let rep = top.rep();
        if !rep.bit1 {
            return Ok(false);
        }
        if rep.id == 17 && self.fall.carry {
            return Ok(false);
        }
        // (lane aibody) an AI's controller: its anims 17, 19, 25, 99, 100 and PistolStand2Prone are not cut
        if self.ai.0 && (matches!(rep.id, 17 | 19 | 25 | 99 | 100) || cx.types.get("PistolStand2Prone").is_some_and(|&t| t == rep.id as i32)) {
            return Ok(false);
        }
        let back = top.flags & flag::REVERSE != 0;
        let t = top.tfrac;
        // (the first anim, then its overlays: the last one's cut-in point)
        let last = match rep.overlays.last() {
            Some((s, _)) => s.ok_or("an overlay without its script")?,
            None => rep.script.ok_or("no script")?,
        };
        let x = cx.common(last)?.tune.no_interrupt;
        Ok(if back { t < 1.0 - x } else { t > x })
    }

    /// `CheckAnim()`: the top blend's end -- done, flag 16 set and the control moved on; the ends
    /// that carry a stance, a set, a body or a callback refused.
    fn check_anim(&mut self, cx: &Ctx) -> R<bool> {
        let dt = self.m_2e0;
        let done = self.top()?.is_done(cx.motion, dt)?;
        if self.is_current(cx, 46) && self.top()?.flags & flag::REVERSE != 0 && self.top()?.tfrac < 0.2 {
            return Err("the ladder's start (CheckAnim's 46): not written");
        }
        if !done {
            return Ok(false);
        }
        let top = self.top_mut()?;
        top.flags |= flag::F10;
        if top.ctrl == 1 {
            top.ctrl = 2;
        }
        if top.ctrl == 2 {
            return Ok(false);
        }
        let back = top.flags & flag::REVERSE != 0;
        match top.rep().id {
            44 => return Err("CheckAnim's end of 44 (func_005B3890): not written"),
            // lane S10: the swap's end -- back to the rifle (func_005A60D0(1, 0)) or on with the
            // pistol (func_005A60D0(2, 0): the rifle stowed, the parts' work)
            53..=55 => self.change_mode(cx, if back { 1 } else { 2 })?,
            _ => {}
        }
        let top = self.top()?;
        if top.m_20 {
            return Err("a climb blend's end (func_005781C0): not written");
        }
        // (lane pplayer12) EitherBlend1 (0x3DEEE8 / 0x3DEEF0) of a local SEAL: held while stunned or in the air, else on
        // to the callbacks (the caller pops: PopBlend's chain)
        if self.is_current(cx, cx.t("EEE8")) || self.is_current(cx, cx.t("EEF0")) {
            if self.stunned || self.airborne {
                return Ok(false);
            }
        }
        for n in ["EF40", "EED0", "EED8", "EEF0", "EF08", "F108", "F110", "F0E0", "F0E8"] {
            if self.is_current(cx, cx.t(n)) {
                return Err("CheckAnim's end of a fall's, climb's, death's or item's blend: not written");
            }
        }
        if self.is_current(cx, cx.t("BuddyCarryPickup")) || self.is_current(cx, cx.t("BuddyCarriedPickup")) {
            return Err("a carry's end: not written");
        }
        for n in ["Stabbed", "ReceiveRestraints"] {
            if self.is_current(cx, cx.t(n)) {
                return Ok(false);
            }
        }
        if let Some(cb) = self.top()?.callback {
            // RunCallback (lane S10: the weapons' parenting), then CheckAnim's answer so far: true
            // only past a stab's or a restraint's end
            self.run_parenting(cb.func)?;
            self.top_mut()?.callback = None;
            let r = self.is_current(cx, cx.t("Stab")) || self.is_current(cx, cx.t("ApplyRestraints"));
            return Ok(r);
        }
        Ok(true)
    }

    /// `UpdateQuadrant(a, b, snap)`.
    fn update_quadrant(&mut self, a: &mut f32, b: &mut f32, snap: bool) {
        if *a == 0.0 && *b == 0.0 {
            self.quadrant = -1;
            return;
        }
        self.lastquadrant = self.quadrant;
        if *b != 0.0 && (*a / *b).abs() <= 0.839 {
            self.quadrant = if *b > 0.0 { 1 } else { 3 };
            if snap {
                *a = 0.0;
                *b = if *b > 0.0 { 1.0 } else { -1.0 };
            }
            return;
        }
        if *a != 0.0 && (*b / *a).abs() <= 0.839 {
            self.quadrant = if *a > 0.0 { 0 } else { 2 };
            if snap {
                *a = if *a > 0.0 { 1.0 } else { -1.0 };
                *b = 0.0;
            }
            return;
        }
        let l = self.lastquadrant;
        self.quadrant = if *a > 0.0 && *b > 0.0 {
            match l {
                0 => 0,
                1 | 2 => 1,
                3 => 0,
                _ => 1,
            }
        } else if *a < 0.0 && *b > 0.0 {
            match l {
                0 | 1 => 1,
                2 | 3 => 2,
                _ => 1,
            }
        } else if *a < 0.0 && *b < 0.0 {
            match l {
                0 => 3,
                1 | 2 => 2,
                3 => 3,
                _ => 3,
            }
        } else {
            match l {
                0 | 1 => 0,
                2 | 3 => 3,
                _ => 3,
            }
        };
        if snap {
            let (na, nb) = match self.quadrant {
                0 => (1.0, 0.0),
                1 => (0.0, 1.0),
                2 => (-1.0, 0.0),
                _ => (0.0, -1.0),
            };
            *a = na;
            *b = nb;
        }
    }

    /// `SmoothXZThrottles(x, z)` (a player's): each throttle's step held to its easing rate, a
    /// jump past 0.78 (side) or 0.9 (move) taken whole with the parts saved and both
    /// interpolations 0.2.
    fn smooth_xz(&mut self, cx: &Ctx, x: &mut f32, z: &mut f32) -> bool {
        // (lane aibody) an AI's throttles are not eased (SOCOM II's exit: nothing written, false)
        if self.ai.0 {
            return false;
        }
        let mut changed = false;
        let ease8 = |t: f32| {
            let mut p = 1.0 - t.abs();
            p *= p;
            p *= p;
            p *= p;
            1.0 - p
        };
        let [a0, b0, c0, d0] = cx.ease;
        let mut nz = *z;
        let mut nx = *x;
        let px = self.prevx;
        let pz = self.prevz;
        let a = a0 + (b0 - a0) * ease8(nx);
        let d = c0 + (d0 - c0) * ease8(nz);
        let dt = self.m_2e0;
        if ((nx - px) / dt).abs() > a {
            nx = if nx > px { px + a * dt } else { px - a * dt };
            changed = true;
        }
        if ((nz - pz) / dt).abs() > d {
            nz = if nz > pz { pz + d * dt } else { pz - d * dt };
            changed = true;
        }
        let mut snap = false;
        let dx = (*x - px).abs() / dt;
        if px.abs() > 0.78 && dx > 0.78 * 10.0 {
            nx = *x;
            snap = true;
        }
        let dz = (*z - pz).abs() / dt;
        if pz.abs() > 0.9 && dz > 0.9 * 10.0 {
            nz = *z;
            snap = true;
        }
        if snap {
            self.stack.note_save();
            self.stack.interp1 = 0.2;
            self.stack.interp2 = 0.2;
        }
        *x = nx;
        *z = nz;
        changed
    }

    /// `IsStopped(x, z, t)`.
    fn is_stopped(&self, cx: &Ctx, x: f32, z: f32, t: f32) -> bool {
        let s = cx.slack;
        if !blend::close_enough(z, 0.0, s) {
            return false;
        }
        let band = |x: f32| x < s + t * (t * (0.3 - s)) && x > -(1.5 * s + t * (t * (0.5 - 1.5 * s)));
        if self.is_turning {
            return band(x);
        }
        if self.is_moving {
            return blend::close_enough(x, 0.0, s);
        }
        let l = (x * x + t * t).sqrt();
        if blend::close_enough(l, 0.0, s) {
            return true;
        }
        band(x)
    }

    /// The top blend's weight in a blendable's anims (StandStill's and InStateCrouch's strafe sums).
    fn strafe_sum(&self, bl: &Blendable) -> R<f32> {
        let mut sum = 0.0f32;
        for a in &self.top()?.anims {
            if contains(bl, a.id as i32) {
                sum += a.wt;
            }
        }
        Ok(sum)
    }

    fn foot_of(foot: i32) -> i16 {
        if (17..48).contains(&foot) { 32 } else { 2 }
    }

    /// `StandStill(x, z)`.
    fn stand_still(&mut self, cx: &Ctx, _x: f32, z: f32) -> R<()> {
        let foot = self.top()?.this_foot();
        if !self.is_current(cx, 1) {
            let sum = if z >= 0.0 {
                let s = self.strafe_sum(&cx.moves.get()[3])?;
                s
            } else {
                -self.strafe_sum(&cx.moves.get()[2])?
            };
            self.clear_stack(cx, 1, true)?;
            self.last_foot = if sum > 0.6 {
                2
            } else if sum < -0.6 {
                32
            } else if self.is_turning {
                2
            } else {
                Self::foot_of(foot)
            };
            if !self.is_current(cx, 1) {
                self.pop(cx)?;
                self.push(cx, 1, 0, false)?;
            }
        }
        self.turnip = [0.0; 4];
        self.is_turning = false;
        self.is_moving = false;
        self.set_rep_wt(1.0)?;
        self.is_moving = false;
        self.is_turning = false;
        Ok(())
    }

    /// The turn's envelope begun (`m_turnip.Start(0.8, 3000, 0.4)`, its time full).
    fn turnip_start(&mut self) {
        self.turnip = [0.8, 3000.0, 0.4, 0.0];
        self.turnip[3] = self.turnip[1] + self.turnip[2];
    }

    /// `StandTurning(turn)`.
    fn stand_turning(&mut self, cx: &Ctx, turn: f32) -> R<()> {
        let foot = self.top()?.this_foot();
        if !self.is_current(cx, 16) {
            self.clear_stack(cx, 1, true)?;
            self.push(cx, 16, 0, false)?;
            if !self.limp {
                return Ok(());
            }
            self.last_foot = Self::foot_of(foot);
            if self.last_foot == 32 {
                self.top_mut()?.tfrac = 0.5;
            }
            // TurnSetup: the feet's bits only (the foot pin's latches: crate::pose::FootPin)
            self.turn_setups += 1;
            self.turnip_start();
        }
        self.is_turning = true;
        self.is_moving = false;
        self.turn_control(cx, turn)
    }

    /// `TurnControl(turn)`.
    fn turn_control(&mut self, cx: &Ctx, turn: f32) -> R<()> {
        self.set_rep_wt(1.0)?;
        let r = 2.0 * -turn;
        let neg = r < 0.0;
        let mut a = r.abs();
        let cap = match self.stack.state {
            0 | 9 | 10 => Some(0.6f32),
            1 => Some(0.3),
            2 => Some(0.35),
            _ => None,
        };
        if let Some(c) = cap {
            a *= c;
            if a > c {
                a = c;
            }
        }
        self.set_rep_playback(cx, if neg { -a } else { a })
    }

    /// `StandMove`: unless a move anim (2-4) is up, cleared to the base and 2 pushed; the move.
    fn stand_move(&mut self, cx: &Ctx, x: f32, z: f32) -> R<()> {
        if !self.is_current(cx, 2) && !self.is_current(cx, 3) && !self.is_current(cx, 4) {
            self.clear_to_base(cx, false)?;
            let st = self.stack.state;
            self.push(cx, 2, st, false)?;
            if !self.limp {
                return Ok(());
            }
        }
        self.turnip = [0.0; 4];
        self.is_turning = false;
        self.is_moving = true;
        self.move_control(cx, x, z)
    }

    /// `func_00583350(a, x, b, z)`: the move's split -- the second throttle's share as an angle's
    /// fraction, its complement, the length (at most 1).
    fn split(cx: &Ctx, x: f32, mut z: f32) -> (f32, f32, f32) {
        if z.abs() <= cx.slack {
            z = 0.0;
        }
        let len = (z * z + x * x).sqrt();
        let ax = x.abs();
        let mut a = 0.0f32;
        if len > 0.0 {
            a = ax / len;
        }
        if a >= 1.0 {
            a = 1.0;
        } else if a <= 0.0 {
            a = 0.0;
        } else {
            a = 0.63661975 * a.asin();
            if a > 1.0 {
                a = 1.0;
            } else if a < 0.0 {
                a = 0.0;
            }
        }
        let b = 1.0 - a;
        (a, b, if len > 1.0 { 1.0 } else { len })
    }

    /// `MixAnims(list, blendable, scale, wt)`: the bands the speed falls in mixed into the list.
    fn mix(&mut self, cx: &Ctx, list: &mut Vec<ActiveAnim>, bl: &Blendable, scale: f32, wt: f32) -> R<i32> {
        if wt <= 0.0 || bl[0].ty <= -1 {
            return Ok(0);
        }
        let speed = scale.abs();
        let (mut lo, mut hi) = (100.0f32, 0.0f32);
        let (mut min_t, mut max_t) = (-1i32, -1i32);
        let (mut max_end, mut min_end) = (hi, lo);
        let mut taken: Vec<ActiveAnim> = Vec::new();
        let first = cx.script(bl[0].ty, 0)?.ok_or("a band's type with no script")?;
        let f = cx.common(first)?.tune.scale;
        let s = 100.0 * speed * f;
        for band in bl {
            let ty = band.ty;
            if ty == -1 {
                break;
            }
            let script = cx.script(ty, 0)?.ok_or("a band's type with no script")?;
            let sc = cx.common(script)?;
            let (min, max) = (band.t0, band.t1);
            if min < min_end {
                min_end = min;
                min_t = ty;
            }
            if max > max_end {
                max_end = max;
                max_t = ty;
            }
            if min <= s && s <= max {
                let top = self.top_mut()?;
                let mut a = match top.find_anim(ty as i16) {
                    Some(i) => {
                        let mut a = top.anims.remove(i);
                        a.overlays.clear();
                        a
                    }
                    None => {
                        let sref = match cx.script(ty, self.weapon_id)? {
                            Some(s) => s,
                            None => cx.script(ty, 0)?.ok_or("MixAnims: no script (a null anim written)")?,
                        };
                        ActiveAnim::new(sref, -1)
                    }
                };
                a.id = ty as i16;
                a.set_playback(cx.common(a.script.ok_or("no script")?)?, scale * sc.tune.scale);
                taken.push(a);
                if max < lo {
                    lo = max;
                }
                if min > hi {
                    hi = min;
                }
            }
        }
        if taken.is_empty() {
            if s < min_end {
                if speed != scale {
                    min_end = -min_end;
                }
                let sr = cx.script(min_t, 0)?.ok_or("no script")?;
                let mut a = ActiveAnim::new(sr, -1);
                a.set_playback(cx.common(sr)?, min_end / 100.0);
                taken.push(a);
            } else if s > max_end {
                if speed != scale {
                    max_end = -max_end;
                }
                let sr = cx.script(max_t, 0)?.ok_or("no script")?;
                let mut a = ActiveAnim::new(sr, -1);
                a.set_playback(cx.common(sr)?, max_end / 100.0);
                taken.push(a);
            }
        }
        let n = taken.len();
        if n == 0 {
            return Ok(0);
        }
        if n > 2 {
            return Err("MixAnims: more than two bands at once");
        }
        if wt < 1.0 {
            blend::renorm(list, 1.0 - wt);
        }
        let push = |mut a: ActiveAnim, w: f32, list: &mut Vec<ActiveAnim>| -> R<()> {
            if list.len() >= blend::MAX_ANIMS {
                return Err("an anim list past its eight");
            }
            a.wt = w;
            list.push(a);
            Ok(())
        };
        if n == 2 {
            let t = (s - hi) / (lo - hi);
            let t1 = taken.pop().unwrap();
            let t0 = taken.pop().unwrap();
            if t >= 1.0 {
                push(t1, wt, list)?;
            } else if t > 0.0 {
                push(t0, (1.0 - t) * wt, list)?;
                push(t1, t * wt, list)?;
            } else {
                push(t0, wt, list)?;
            }
        } else {
            push(taken.pop().unwrap(), wt, list)?;
        }
        Ok(n as i32)
    }

    /// `func_0058BAB0`: the list's anims of a blendable played at a rate scaled.
    fn scale_rate(list: &mut [ActiveAnim], bl: &Blendable, scale: f32) {
        for a in list {
            let rate = a.playback;
            if contains(bl, a.id as i32) {
                a.playback = scale * rate;
            }
        }
    }

    /// `MoveControl(z, x)`: the standing move.
    fn move_control(&mut self, cx: &Ctx, z: f32, x: f32) -> R<()> {
        let mut list = Vec::new();
        let (side, _fwd, len) = Self::split(cx, x, z);
        if !(z.abs() <= cx.slack) && side < 1.0 {
            if !(z < 0.0) {
                self.mix(cx, &mut list, &cx.moves.get()[0], len, 1.0)?;
            } else {
                self.mix(cx, &mut list, &cx.moves.get()[1], -len, 1.0)?;
                Self::scale_rate(&mut list, &cx.moves.get()[1], -1.0);
            }
        }
        if !(x.abs() <= cx.slack) && !(side <= 0.0) {
            if !(x < 0.0) {
                self.mix(cx, &mut list, &cx.moves.get()[3], len, side)?;
            } else {
                self.mix(cx, &mut list, &cx.moves.get()[2], -len, side)?;
                Self::scale_rate(&mut list, &cx.moves.get()[2], -1.0);
            }
        }
        if list.is_empty() {
            return self.clear_stack(cx, 1, true);
        }
        let strafe = if x >= 0.0 { &cx.moves.get()[3] } else { &cx.moves.get()[2] };
        for a in &mut list {
            if contains(strafe, a.id as i32) {
                a.dfrac = 0.0;
            }
        }
        let m = cx.motion;
        self.top_mut()?.set_blend_anims(m, list);
        Ok(())
    }

    /// `CrouchMoveControl(z, x)`.
    fn crouch_move_control(&mut self, cx: &Ctx, z: f32, x: f32) -> R<()> {
        let mut list = Vec::new();
        let (side, fwd, len) = Self::split(cx, x, z);
        match self.quadrant {
            0 => {
                self.mix(cx, &mut list, &cx.moves.get()[7], len, 1.0)?;
            }
            1 => {
                self.mix(cx, &mut list, &cx.moves.get()[4], len, 1.0)?;
            }
            2 => {
                self.mix(cx, &mut list, &cx.moves.get()[6], -len, 1.0)?;
                Self::scale_rate(&mut list, &cx.moves.get()[6], -1.0);
            }
            3 => {
                self.mix(cx, &mut list, &cx.moves.get()[5], -len, 1.0)?;
                Self::scale_rate(&mut list, &cx.moves.get()[5], -1.0);
            }
            _ => {}
        }
        self.f60 = x;
        self.f64 = z;
        self.f68 = side;
        self.f6c = fwd;
        if list.is_empty() {
            return self.clear_stack(cx, 2, true);
        }
        for a in &mut list {
            if contains(&cx.moves.get()[7], a.id as i32) {
                a.dfrac = 0.5;
            }
        }
        let m = cx.motion;
        self.top_mut()?.set_blend_anims(m, list);
        let last = self.lastquadrant;
        if last >= 0 && last != self.quadrant {
            self.stack.note_save();
            let t = cx.common(self.top()?.anims[0].script.ok_or("no script")?)?.tune.blend_time;
            self.stack.interp1 = t;
            self.stack.interp2 = t;
        }
        Ok(())
    }

    /// `InStateStand()` (no carry).
    fn in_state_stand(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        let (mut x, mut z, t) = (self.m_240, self.m_244, self.m_23c);
        self.special_sets()?;
        let still_z = blend::close_enough(z, 0.0, cx.slack);
        let still_x = blend::close_enough(x, 0.0, cx.slack);
        let still_t = blend::close_enough(t, 0.0, cx.slack_t);
        if !still_z || !still_x {
            env.slope(self, &mut z, &mut x)?;
            self.smooth_xz(cx, &mut z, &mut x);
        }
        self.m_244 = z;
        self.m_240 = x;
        let s = cx.slack;
        let band = x < s + t * (t * (0.3 - s)) && x > -(1.5 * s + t * (t * (0.5 - 1.5 * s)));
        if self.is_moving {
            if still_z && still_x {
                if still_t {
                    self.stand_still(cx, x, z)
                } else {
                    self.stand_turning(cx, t)
                }
            } else {
                self.stand_move(cx, x, z)
            }
        } else if self.is_turning {
            if still_z && band {
                if still_t {
                    self.stand_still(cx, x, z)
                } else {
                    self.stand_turning(cx, t)
                }
            } else {
                self.stand_move(cx, x, z)
            }
        } else if !still_z || !still_x {
            self.stand_move(cx, x, z)
        } else if still_t {
            self.stand_still(cx, x, z)
        } else {
            self.stand_turning(cx, t)
        }
    }

    /// `InStateCrouch()` (a player's).
    fn in_state_crouch(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        if !self.can_crouch(cx) {
            self.desired_state = STAND;
            self.stance_changed = true;
            return self.stand(cx, 1);
        }
        let (x, z, t) = (self.m_240, self.m_244, self.m_23c);
        self.special_sets()?;
        let (mut move_x, mut move_z) = (x, z);
        let (mut qz, mut qx) = (z, x);
        self.update_quadrant(&mut qz, &mut qx, false);
        let foot = self.top()?.this_foot();
        if self.is_stopped(cx, x, z, t) {
            if blend::close_enough(t, 0.0, cx.slack_t) {
                if !self.is_current(cx, 18) {
                    let sum = self.strafe_sum(&cx.moves.get()[7])?;
                    let mut n = 12;
                    while self.count() > 2 && n > 0 {
                        self.pop(cx)?;
                        n -= 1;
                    }
                    if n > 0 {
                        self.top_mut()?.ctrl = 0;
                        self.desired_stance = STANCE_NONE;
                    }
                    self.last_foot = if sum > 0.6 {
                        2
                    } else if sum < -0.6 {
                        32
                    } else if self.is_turning {
                        2
                    } else {
                        Self::foot_of(foot)
                    };
                    if !self.is_current(cx, 18) {
                        if self.count() > 1 {
                            self.pop(cx)?;
                        }
                        self.push(cx, 18, 1, false)?;
                    }
                    if !self.is_current(cx, 18) {
                        self.desired_state = STAND;
                        self.stance_changed = true;
                        return self.stand(cx, 1);
                    }
                }
                self.turnip = [0.0; 4];
                if self.bit_21c_2 {
                    self.push(cx, 17, 1, false)?;
                } else {
                    self.set_rep_wt(1.0)?;
                    self.is_moving = false;
                    self.is_turning = false;
                }
                self.bit_21c_2 = false;
                Ok(())
            } else {
                self.bit_21c_2 = false;
                if !self.is_current(cx, 21) {
                    self.clear_stack(cx, 2, true)?;
                    self.push(cx, 21, 1, false)?;
                    if !self.is_current(cx, 21) {
                        return Ok(());
                    }
                    self.last_foot = Self::foot_of(foot);
                    if self.last_foot == 32 {
                        self.top_mut()?.tfrac = 0.5;
                    }
                    self.turnip_start();
                }
                self.is_turning = true;
                self.is_moving = false;
                self.turn_control(cx, t)
            }
        } else {
            let len2 = move_z * move_z + move_x * move_x;
            let mut run = 14.8f32 * 14.8 * len2 >= 12.4f32 * 12.4;
            if run && env.root_below(self, 9.0)? {
                run = env.ok_to_stand(self, STAND)?;
            }
            if run {
                self.bit_21c_2 = true;
                env.slope(self, &mut move_z, &mut move_x)?;
                self.smooth_xz(cx, &mut move_z, &mut move_x);
                self.m_244 = move_z;
                self.m_240 = move_x;
                self.stand_move(cx, move_x, move_z)
            } else {
                self.bit_21c_2 = false;
                if !self.is_current(cx, 20) && !self.is_current(cx, 9) {
                    self.clear_to_base(cx, false)?;
                    self.push(cx, 20, 1, false)?;
                    if !self.is_current(cx, 20) {
                        return Ok(());
                    }
                }
                let scale = 14.0 / (14.8 * len2.sqrt());
                move_z *= scale;
                move_x *= scale;
                env.slope(self, &mut move_z, &mut move_x)?;
                self.smooth_xz(cx, &mut move_z, &mut move_x);
                self.m_244 = move_z;
                self.m_240 = move_x;
                self.is_turning = false;
                self.is_moving = true;
                self.crouch_move_control(cx, move_x, move_z)
            }
        }
    }

    /// `InStateProne()` (a player's).
    fn in_state_prone(&mut self, cx: &Ctx) -> R<()> {
        if !self.can_prone() {
            self.desired_state = CROUCH;
            self.stance_changed = true;
            return self.crouch(cx);
        }
        let (x, z, t) = (self.m_240, self.m_244, self.m_23c);
        self.special_sets()?;
        let (mut qz, mut qx) = (z, x);
        self.update_quadrant(&mut qz, &mut qx, false);
        let foot = self.top()?.this_foot();
        if self.is_stopped(cx, x, z, t) {
            if blend::close_enough(t, 0.0, cx.slack_t) {
                let mut n = 12;
                while self.count() > 2 && n > 0 {
                    self.pop(cx)?;
                    n -= 1;
                }
                if n > 0 {
                    self.top_mut()?.ctrl = 0;
                    self.desired_stance = STANCE_NONE;
                }
                if !self.is_current(cx, 26) {
                    self.clear_stack(cx, 1, true)?;
                    self.push(cx, 26, 2, false)?;
                }
                self.set_rep_wt(1.0)?;
                self.is_moving = false;
                self.is_turning = false;
                Ok(())
            } else {
                if !self.is_current(cx, 28) {
                    self.clear_stack(cx, 2, true)?;
                    self.push(cx, 28, 2, false)?;
                    self.last_foot = Self::foot_of(foot);
                }
                self.is_moving = false;
                self.is_turning = true;
                self.turn_control(cx, t)
            }
        } else {
            self.is_moving = true;
            self.is_turning = false;
            self.prone_control(cx, x, z)
        }
    }

    /// `ProneControl(x, _, z)`.
    fn prone_control(&mut self, cx: &Ctx, mut x: f32, mut z: f32) -> R<()> {
        if self.inwater && !(self.waterdepth <= 1.5) {
            self.desired_state = CROUCH;
            self.stance_changed = true;
            return self.crouch(cx);
        }
        let zero = 0.0f32;
        match self.quadrant {
            0 | 2 => x = 0.0,
            1 | 3 => z = 0.0,
            _ => return Err("ProneControl with no quadrant returns a null blend"),
        }
        let (ax, az) = (x.abs(), z.abs());
        let mut speed = if ax > az { ax } else { az };
        let len = (x * x + z * z).sqrt();
        let mut t = 0.0f32;
        if len > t {
            t = az / len;
        }
        if t > 1.0 {
            t = 1.0;
        } else if t < zero {
            t = zero;
        }
        if t < 1.0 && !self.is_current(cx, 27) {
            self.clear_stack(cx, 2, true)?;
            self.push(cx, 27, 2, false)?;
        }
        if t > zero {
            let ty = if z >= zero { cx.t("ProneRStrafe") } else { cx.t("ProneLStrafe") };
            if !self.is_current(cx, ty) {
                self.clear_stack(cx, 2, true)?;
                self.push(cx, ty, 2, false)?;
            }
        }
        self.set_rep_wt(1.0)?;
        if self.lastquadrant >= 0 && self.lastquadrant != self.quadrant {
            self.stack.note_save();
            let bt = cx.common(self.top()?.anims[0].script.ok_or("no script")?)?.tune.blend_time;
            self.stack.interp1 = bt;
            self.stack.interp2 = bt;
        }
        if x < zero {
            speed = -speed;
        }
        let rate = speed * cx.common(self.top()?.anims[0].script.ok_or("no script")?)?.tune.scale;
        self.set_rep_playback(cx, rate)
    }

    /// `SealAnim(pop)`.
    fn seal_anim(&mut self, cx: &Ctx, env: &mut dyn Env, pop: bool) -> R<()> {
        if self.stack.top().is_none() {
            return Ok(());
        }
        if pop {
            let state = self.top()?.state as i32;
            if state == 8 {
                // (lane combat3) a dead blend's end: kept on top (airborne, as it is), else the body dead
                // (BodySetState(8): the controller's OnStateChange the AI's) and the blend held at its end
                if !self.airborne {
                    self.stack.state = 8;
                    self.top_mut()?.tfrac = 1.0;
                }
                return Ok(());
            }
            if !self.pop(cx)? {
                return Err("SealAnim's pop emptied the stack");
            }
            let bstate = self.top()?.state as i32;
            if bstate == 3 {
                self.stack.state = 3;
            } else {
                self.stack.state = state;
                if state == 6 {
                    self.stack.state = bstate;
                }
            }
            if self.top()?.flags & flag::LOOPED == 0 {
                return Ok(());
            }
            if self.stack.state == 6 {
                return Err("SealAnim's pop into the air (m_alt from the node): not written");
            }
        } else {
            self.stack.state = self.top()?.state as i32;
        }
        if self.top()?.flags & flag::LOOPED == 0 {
            return Ok(());
        }
        self.f68 = -99.0;
        self.f6c = -99.0;
        match self.stack.state {
            0 => self.in_state_stand(cx, env),
            1 => self.in_state_crouch(cx, env),
            2 => self.in_state_prone(cx),
            3 => Ok(()),
            8 => Ok(()),
            4 => Err("InStateHang: not written"),
            5 => Err("InStateClimbLadder: not written"),
            6 => self.in_air_control(cx),
            7 => Err("the idle state: not written"),
            9 | 10 => Err("a carry's state: not written"),
            _ => Err("SealAnim's default state (the blends cleared, standing): not written"),
        }
    }

    /// `InAirControl()`: the top's representative weighted whole, played at the larger throttle's
    /// size (the sign of m_240's) times its script's playback rate.
    fn in_air_control(&mut self, cx: &Ctx) -> R<()> {
        let (x, z) = (self.m_240, self.m_244);
        let (ax, az) = (x.abs(), z.abs());
        let mut sz = if ax > az { ax } else { az };
        if x < 0.0 {
            sz = -sz;
        }
        self.set_rep_wt(1.0)?;
        // (the script's m_1c: motion.rdr's tuning, `Tuning::scale`)
        let k = cx.common(self.top()?.anims[0].script.ok_or("no script")?)?.tune.scale;
        self.set_rep_playback(cx, sz * k)
    }

    /// Tick's anim step for a grounded player SEAL (seal.cpp's CZSealBody::Tick from the top blend's
    /// type on, to the anim step's end): the action and the jump refused, PostCheckDIDown's ground
    /// kept (an airborne SEAL refused), SealAnim -- after CheckAnim when a non-looping blend is
    /// done or the throttles interrupt it -- the overlay's trigger refused.
    pub fn tick_anim(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        if self.stack.state == 8 {
            // (lane combat3) Tick returns here for a dead body (after the controller's tick): no anim step
            return Ok(());
        }
        // (Tick reads the top blend's type before the jump: a jump's push skips the anim step's
        // end tests below)
        let ty0 = self.top()?.anim_type;
        if self.action_jump {
            // Tick: under a top blend with flag 0x40, in a state other than the ladder's or the
            // hang's, the jump taken (func_0057E1B0); else (the action held) refused
            let st = self.stack.state;
            if self.top()?.flags & 0x40 == 0 || st == 5 || st == 4 {
                return Err("the jump asked off a looping top blend or on a ladder or a hang: not written");
            }
            self.action_jump = false;
            self.jump(cx, env)?;
        }
        // (lane pplayer11) the dive's end: the 0x3DEF08 anim on the ground with its slide spent -- popped,
        // bits 9 and 10 cleared, func_00580360's landing on m_1364, m_1364 0
        let m = self.fall.m_1350;
        if self.is_current(cx, cx.t("EF08")) && !self.airborne && m[0] * m[0] + m[1] * m[1] + m[2] * m[2] == 0.0 {
            self.pop(cx)?;
            self.fall.bit9 = false;
            self.fall.bit10 = false;
            self.fall.jumped = false;
            self.falling_damage(cx, 1.2 * self.fall.m_1364)?;
            self.fall.m_1364 = 0.0;
        }
        if self.fall.gravity != 0.0 {
            // lane S8: PostCheckDIDown, its fall step and its landing (the fall's state the
            // record's at Tick's start: mrun)
            self.post_check_di_down(cx, env)?;
        } else if self.airborne {
            return Err("airborne (PostCheckDIDown's cut and the fall): not written");
        }
        self.fc80 = 1.0;
        let ty = ty0;
        let looped = self.top()?.flags & flag::LOOPED != 0;
        if !looped {
            if ty == self.top()?.anim_type {
                let mut moving = false;
                // (lane S16: the blend's time and direction kept for the moving overlay)
                let mut over: Option<(f32, bool)> = None;
                let dead = self.top()?.state == 8;
                if (self.can_interrupt(cx)? && !dead) || ty == 53 {
                    if !(self.m_240.abs() <= 0.1) || !(self.m_244.abs() <= 0.1) || !(self.m_23c.abs() <= 0.1) {
                        moving = true;
                        let top = self.top()?;
                        over = Some((top.tfrac, top.flags & flag::REVERSE != 0));
                    }
                }
                if !moving {
                    moving = self.check_anim(cx)?;
                }
                if moving {
                    if over.is_some() && ty == 17 && self.fall.carry {
                        return Err("a carry let go by the move (m_carry): not written");
                    }
                    self.top_mut()?.ctrl = 0;
                    self.seal_anim(cx, env, moving)?;
                    // a reload or the swap cut by the move goes on as the body's overlay (lane S16)
                    if let Some((t, rifle)) = over {
                        self.overlay_from_moving(cx, ty as i32, t, rifle)?;
                    }
                }
            }
        } else {
            self.seal_anim(cx, env, false)?;
        }
        // func_0057A010(t, top->Propagate(dT, false)): the overlay's trigger (lane S16: crate::overlay);
        // its argument's Propagate clears the top's hold (flag 8) though it keeps the fraction
        let (m, dt) = (cx.motion, self.m_2e0);
        let t = self.top()?.tfrac;
        let t1 = self.top_mut()?.propagate(m, dt, false)?;
        let saves = self.ov_saves;
        let changed = self.overlay_trigger(cx, t, t1)?;
        if self.ov_saves != saves {
            env.save_overlay_parts()?;
        }
        if changed {
            // SealTop, SealAnim(false): the swap's overlay made the item the pistol's
            self.seal_anim(cx, env, false)?;
        }
        Ok(())
    }

    /// Tick_0's step of the top blend (`func_0057A330`, the velocity's part): the item's overlays
    /// (none for the rifle's own types), the blend run on and placed, `m_velM` from its anims, the
    /// quadrant hold, the throttle scale (`data_0064FC80`), the turn in place's root travel.
    pub fn tick0(&mut self, cx: &Ctx, env: &mut dyn Env) -> R<()> {
        if self.stack.top().is_none() {
            return Ok(());
        }
        // func_00579EF0: the body's overlay run on (lane S16: crate::overlay)
        let saves = self.ov_saves;
        self.overlay_tick(cx)?;
        if self.ov_saves != saves {
            env.save_overlay_parts()?;
        }
        // the item's overlays on each anim of the top blend (func_0058C9E0; lane S10: crate::kit)
        self.item_overlays(cx)?;
        self.changing_now = self.is_changing_weapons(cx, true).ok();
        let m = cx.motion;
        let dt = self.m_2e0;
        let top = self.top_mut()?;
        let t0 = top.tfrac;
        match top.ctrl {
            2 => {
                top.synch(m)?;
                self.vel_m = [0.0; 3];
            }
            3 => return Err("a blend's control 3 (Slide): not written"),
            _ => {
                if self.animset & 16 != 0 && self.is_current(cx, 1) {
                    return Err("the turret's blend (func_00585CD0): not written");
                }
                let top = self.top_mut()?;
                top.propagate(m, dt, true)?;
                top.synch(m)?;
                let mut v = top.velocity(m)?;
                if self.f68 != -99.0 {
                    let q = crate::record::Quad {
                        skip_move: false,
                        f68: self.f68,
                        f6c: self.f6c,
                        f60: self.f60,
                        f64: self.f64,
                        quadrant: self.quadrant as i32,
                    };
                    v = crate::body::quadrant_hold(v, &q);
                    self.f68 = -99.0;
                    self.f6c = -99.0;
                }
                if self.is_current(cx, cx.t("EAE8")) {
                    // the jump's anim: with the throttles still (each within data_003F3428 of 0)
                    // the anim's own velocity kept; moving, the eased throttles times the move's
                    // reach (GetMaxXMotion / GetMaxZMotion) -- not written
                    let xs = blend::close_enough(self.m_244, 0.0, cx.slack);
                    let zs = blend::close_enough(self.m_240, 0.0, cx.slack);
                    if !xs || !zs {
                        return Err("the 0x3DEAE8 anim's throttle velocity (GetMaxXMotion, GetMaxZMotion): not written");
                    }
                }
                let k = self.fc80;
                self.vel_m = v.map(|x| x * k);
            }
        }
        if self.stunned {
            return Err("stunned: not written");
        }
        let top = self.top()?;
        let t1 = top.tfrac;
        if let Some(cb) = top.callback
            && top.is_trigger_time(cb.tfrac, t0, t1)
        {
            // RunCallback: the weapons' parenting (lane S10: crate::kit -- the parts' work only),
            // then the callback cleared
            self.run_parenting(cb.func)?;
            self.top_mut()?.callback = None;
        }
        // (lane n37) the blend's CallbackTick: each anim's archive callbacks whose fraction the step passed
        let top = self.top()?;
        if top.flags & blend::flag::CALLBACKS != 0 {
            let mut made = Vec::new();
            for a in &top.anims {
                let Some(c) = a.script.and_then(|s| s.get(cx.motion)) else { continue };
                for (name, tf) in &c.tune.zcallbacks {
                    if top.is_trigger_time(*tf, t0, t1) {
                        made.push(name.clone());
                    }
                }
            }
            self.zcalls.0.extend(made);
        }
        // the overlay's callback (lane S16)
        self.overlay_callback_tick(cx)?;
        if self.is_current(cx, cx.t("EAE0")) {
            self.vel_m = [0.0; 3];
        }
        if self.top()?.homing {
            return Err("a homing blend: not written");
        }
        // the root's travel: the pose's root against the last tick's (16, 21, 28: turns in place)
        let turning = [16, 21, 28, cx.t("BuddyCarryStep")].iter().any(|&t| self.is_current(cx, t));
        let top = self.top()?.clone();
        let root = if turning || self.root_prev.is_some() {
            env.root_pos(self, &top).ok()
        } else {
            None
        };
        if turning {
            if self.was_turning {
                let (Some(p), Some(r)) = (self.root_prev, root) else {
                    return Err("a turn in place's root travel without both poses");
                };
                let d = [p[0] - r[0], p[1] - r[1], p[2] - r[2]];
                let k = 1.0 / dt;
                self.vel_m = d.map(|x| x * k);
            } else {
                self.vel_m = [0.0; 3];
            }
            self.was_turning = true;
        } else {
            self.was_turning = false;
        }
        self.root_prev = root;
        Ok(())
    }

    /// (lane n48) Whether ComputeNextPosition drops the height of `m_velM` and `m_velW` (seal.cpp: no UseVelY, a top
    /// blend that does not loop) until PrePostTick puts `m_f50` back -- what another SEAL reads of the body between.
    pub fn cnp_drops_y(&self, cx: &Ctx) -> bool {
        self.stack.top().is_some_and(|t| {
            !t.anims[0].script.is_some_and(|r| cx.common(r).is_ok_and(|c| c.tune.use_vel_y)) && t.flags & flag::LOOPED == 0
        })
    }

    /// ComputeNextPosition's part of the velocity (seal.cpp's ComputeNextPosition head): the
    /// crawl's `m_dpos` (the top blend 19: 8 over its loop time along z, back when reversed) added,
    /// the controller's fudge (none: a player's is never set here), the height dropped for a blend
    /// that does not loop unless its anim keeps it (UseVelY); the hold (8, 9, 0x3DEED0/D8,
    /// 0x3DEF08: `-m_133c` straight down) refused. Returns `m_f50`, the velocity's y before the drop.
    pub fn cnp_vel(&mut self, cx: &Ctx) -> R<f32> {
        let top = self.top()?.clone();
        if self.is_current(cx, 19) {
            let c = cx.common(top.anims[0].script.ok_or("no script")?)?;
            let t = c.loop_time();
            let z = if top.flags & flag::REVERSE != 0 { -8.0 / t } else { 8.0 / t };
            self.vel_m = [self.vel_m[0] + 0.0, self.vel_m[1] + 0.0, self.vel_m[2] + z];
        }
        // the controller's fudge: m_velM.Add(&ctrl->m_fudge_velM), then zeroed (velR's fudge none here)
        let fv = self.fudge_m;
        self.vel_m = [self.vel_m[0] + fv[0], self.vel_m[1] + fv[1], self.vel_m[2] + fv[2]];
        self.fudge_m = [0.0; 3];
        let mut f50 = 0.0;
        let c = cx.common(top.anims[0].script.ok_or("no script")?)?;
        if !c.tune.use_vel_y {
            f50 = self.vel_m[1];
            if top.flags & flag::LOOPED == 0 {
                self.vel_m[1] = 0.0;
            }
        }
        let held = self.is_current(cx, 8)
            || self.is_current(cx, 9)
            || self.is_current(cx, cx.t("EED0"))
            || self.is_current(cx, cx.t("EED8"))
            || self.is_current(cx, cx.t("EF08"));
        if held && self.fall.gravity != 0.0 {
            // lane S8: held by a jump's or a landing's anim, the move straight down at m_133c
            self.vel_m = [0.0, -self.fall.m_133c, 0.0];
        } else if held {
            return Err("ComputeNextPosition's hold (velM straight down by m_133c): not written");
        }
        Ok(f50)
    }

    /// func_00576860's interpolation: run down by the frame (the pose's smoothing aside).
    pub fn interp_rundown(&mut self) {
        let dt = self.m_2e0;
        let blending = self.stack.interp1 > 0.0;
        if self.m_10d0 <= 0.0 {
            if !blending {
                return;
            }
            self.stack.interp1 -= dt;
            if self.stack.interp1 < 0.0 {
                self.stack.interp1 = 0.0;
            }
        } else if !blending {
            self.m_10d0 -= dt;
            if self.m_10d0 < 0.0 {
                self.m_10d0 = 0.0;
            }
        } else {
            self.stack.interp1 -= dt;
            if self.stack.interp1 < 0.0 {
                self.stack.interp1 = 0.0;
            }
            self.m_10d0 -= dt;
            if self.m_10d0 < 0.0 {
                self.m_10d0 = 0.0;
            }
        }
    }
}

/// `CBlendable::Contains(type)`.
pub fn contains(bl: &Blendable, ty: i32) -> bool {
    for b in bl {
        if b.ty == -1 {
            return false;
        }
        if b.ty == ty {
            return true;
        }
    }
    false
}
