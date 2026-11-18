//! Lane S29: the AI's own rand draws -- the bulk of them, `CSealCtrlAi::AttackTick`'s (seal_ai.cpp, OVL2
//! 0x563E10: SensorPreTick's first call, every sensing AI every frame), computed: which of its paths a tick
//! takes, how many draws each makes and what they roll.
//!
//! The draws are RollTime's (`static inline float RollTime(const float *r)`: the minimum, plus the range
//! times `4.656613e-10f * (float)rand()` when the range is not zero) on the controller's two trigger
//! Rfloats -- `m_734` and `m_73c`, each a minimum and a range -- into `m_748` (the first's roll) and `m_744`
//! (the first's plus the second's):
//! - `func_00565B80` (an attack let go): the weapon put in a state, then the two rolled again. AttackTick
//!   calls it -- each frame -- when the AI's state stack lacks flag 2 (`m_stateStack.m_14 & 2`), when it has
//!   no target or one not held (bit 9 of the target's flags) and not seen for 3 s, when the target is not
//!   held or the frame's ray budget is spent (`b`), and when the magazine is empty;
//! - the firing path (the target held, `b`): with `m_fire`'s flag 0x4000000 and its timeout past 3 s
//!   DropAim and the two rolled; the trigger timer `m_744` run down by dT; at 0 or below `func_00565D30`
//!   (the fire mode and `SetTriggerTimes` by the weapon: the two Rfloats set and rolled) and the two rolled
//!   again.
//!
//! What the firing path reads before its timer -- lane S32, [`gate`] / [`check_gate`]: CanAttackTarget under
//! the hold-fire (bits 16/17 of the word at 0x264, the target's flag 0x400), the push of TARGET or PURSUE (the
//! current state, `stay` -- a broken hold, a sniper rifle, a region of kind 6 --, CanPursue by the state's
//! class, a Navy SEAL unaware, else [`chance`] 0.25: one draw, ours, its answer held to the state the record
//! pushed), func_005658D0 (the stack's BREACH, the target's flag 0x800), the aim's dot (`SetGoalDir(4, the
//! target's vec)` on the node's facing, bit for bit the G line's) against the cone `LerpW` of OVL2's three:
//! whether a tick reaches the timer is computed, and func_00565D30's 0.5 chance drawn here and held to the
//! fire mode it set. Still fed: the magazine's test (ChooseWeapon's ammunition), the callout's chance
//! (`m_5c8`, `m_770` untraced: 2 draws on s29-meetC), func_00565D30's case (the weapon's kind and the
//! target's range: the times it set, its Aw line's). Spraying (func_005659E0: not a Navy SEAL, `m_spraytimer`
//! running) returns before any of it. And the constructor's two rolls (SEAL_AI_PARAMS' CAiTrigger) are computed
//! at each SEAL's making, on the draws before its first placement.
//!
//! The record: socom-port lane S29's `[ai] <id> At` (AttackTick: its inputs, the six trigger words before
//! and after, the draws inside), `Ar` (func_00565B80) and `Aw` (func_00565D30), and every `[rand]` line
//! (PLAT_RAND_TRACE=1): the stream replayed from its seed, each draw the LCG's next.
use crate::ai::Lcg;
use crate::record::hexf;
use crate::target::Tg;

/// The game's one source of draws (newlib's rand: [`Lcg`]). The mission lane hands its own stream in.
pub trait Rand {
    fn rand(&mut self) -> i32;
}

impl Rand for Lcg {
    fn rand(&mut self) -> i32 {
        Lcg::rand(self)
    }
}

/// RollTime / Rfloat's `operator float`: `r[0]`, plus `r[1]` times a draw's fraction when `r[1]` is not
/// zero (single precision, no contraction: the port's `-msse2 -mfpmath=sse -ffp-contract=off`).
pub fn roll_time(r: [f32; 2], g: &mut impl Rand) -> f32 {
    if r[1] == 0.0 {
        return r[0];
    }
    let x = 4.656_613e-10f32 * g.rand() as f32;
    r[0] + r[1] * x
}

/// The draws [`roll_time`] takes on an Rfloat.
pub fn roll_draws(r: [f32; 2]) -> u32 {
    u32::from(r[1] != 0.0)
}

/// The controller's trigger words: `m_734` and `m_73c` (minimum, range), `m_744`, `m_748`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trigger {
    pub t734: [f32; 2],
    pub t73c: [f32; 2],
    pub m744: f32,
    pub m748: f32,
}

impl Trigger {
    pub fn from_words(w: [f32; 6]) -> Trigger {
        Trigger { t734: [w[0], w[1]], t73c: [w[2], w[3]], m744: w[4], m748: w[5] }
    }
    /// bit for bit (the record's hex floats)
    pub fn same(&self, o: &Trigger) -> bool {
        let b = |t: &Trigger| [t.t734[0], t.t734[1], t.t73c[0], t.t73c[1], t.m744, t.m748].map(f32::to_bits);
        b(self) == b(o)
    }
    /// The two rolled (func_00565B80's tail, SetTriggerTimes', the firing path's): `m_748` the first's
    /// roll, `m_744` that plus the second's.
    pub fn roll(&mut self, g: &mut impl Rand) {
        self.m748 = roll_time(self.t734, g);
        self.m744 = self.m748 + roll_time(self.t73c, g);
    }
    /// SEAL_AI_PARAMS' constructor (OVL2 0x60BF40): its CAiTrigger -- these words -- given
    /// `SetTimes(Rfloat(0.5f, 1.2f), Rfloat(0.1f, 0.5f))`: the up time (0x734) the second, the down time
    /// (0x73c) the first, each rolled (`m_marker = m_up_time; m_timer = m_marker + m_dn_time`: the same
    /// two rolls as [`Trigger::roll`]).
    pub fn ai_params(g: &mut impl Rand) -> Trigger {
        let mut t = Trigger { t734: [0.1, 0.5f32 - 0.1f32], t73c: [0.5, 1.2f32 - 0.5f32], m744: 0.0, m748: 0.0 };
        t.roll(g);
        t
    }
    /// The draws one [`Trigger::roll`] takes.
    pub fn roll_draws(&self) -> u32 {
        roll_draws(self.t734) + roll_draws(self.t73c)
    }
    /// SetTriggerTimes (func_00565D30's inline): the second's set first, then the first's, then rolled.
    pub fn set_times(&mut self, a: f32, b: f32, c: f32, d: f32, g: &mut impl Rand) {
        self.t73c = [c, d];
        self.t734 = [a, b];
        self.roll(g);
    }
}

/// What AttackTick reads to choose its path (the `At` line's inputs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackIn {
    pub dt: f32,
    /// the frame's ray budget left (`_diPool.m_8 - _diPool.m_34 > 0`)
    pub b: bool,
    /// the state stack's `m_14`
    pub ss: u32,
    pub navy: bool,
    pub spray: f32,
    pub fire_flags: u32,
    pub fire_timeout: f32,
    /// the game clock and the AI's target
    pub clock: f32,
    pub tg: Tg,
}

/// AttackTick's paths, by what its draws are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Path {
    /// func_005659E0: spraying -- no draws (its ammunition test aside: an empty item stops the spray and
    /// goes on)
    Spray,
    /// no flag 2 on the stack: func_00565B80
    NoFlag2,
    /// no target, or one not held and not seen for 3 s: func_00565B80
    Lost,
    /// a target seen within 3 s but not held, or the ray budget spent: func_00565B80
    NotHeld,
    /// the target held: the firing path
    Fire,
}

/// The path a tick takes from its inputs.
pub fn path(i: &AttackIn) -> Path {
    if !i.navy && i.spray > 0.0 {
        return Path::Spray;
    }
    if i.ss & 2 == 0 {
        return Path::NoFlag2;
    }
    let held = i.tg.held();
    let lost = if i.tg.valid { !held && i.clock - i.tg.time_lost_sight > 3.0 } else { true };
    if lost {
        return Path::Lost;
    }
    if !held || !i.b {
        return Path::NotHeld;
    }
    Path::Fire
}

/// What the firing path's unmodelled part decided (the record's: fed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireFed {
    /// the tick reached the trigger timer (past the fire gate, the no-shoot test and the aim's dot)
    pub reached: bool,
    /// the draws before the timer (ChooseWeapon's, the chances')
    pub pre: u32,
    /// the magazine empty (a reload pushed, or a Navy SEAL's refilled): func_00565B80 and the tick
    /// returns -- before the fire gate
    pub empty_mag: bool,
    /// func_00565D30 at the timer's end: its own draws before SetTriggerTimes (the 0.5 chance) and the
    /// times it set (none: no target, nothing set)
    pub d30: Option<(u32, Option<[f32; 4]>)>,
}

/// One AttackTick's draws, in order: `Fed(n)` draws not modelled, `Roll` one roll of the two Rfloats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Fed(u32),
    Roll,
    /// lane S32: one `Chance(c)` (an Rfloat(0, 1) at or under the chance): its draw ours, the answer kept
    Chance(bool),
}

/// AttackTick's draws on `tr` (the trigger words as the tick finds them), the steps it took. A path whose
/// own steps are not computed (spraying with draws, the firing path without its fed part) refuses.
pub fn attack_tick(tr: &mut Trigger, i: &AttackIn, fire: Option<&FireFed>, g: &mut impl Rand, steps: &mut Vec<Step>) -> Result<Path, &'static str> {
    let p = path(i);
    match p {
        Path::Spray => {}
        Path::NoFlag2 | Path::Lost | Path::NotHeld => {
            tr.roll(g);
            steps.push(Step::Roll);
        }
        Path::Fire => {
            let f = fire.ok_or("the firing path's gate (fed)")?;
            if f.pre > 0 {
                for _ in 0..f.pre {
                    g.rand();
                }
                steps.push(Step::Fed(f.pre));
            }
            if f.empty_mag {
                tr.roll(g);
                steps.push(Step::Roll);
            } else if f.reached {
                if i.fire_flags & 0x400_0000 != 0 && !(i.fire_timeout <= 3.0) {
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
                tr.m744 -= i.dt;
                if tr.m744 <= 0.0 {
                    let (extra, times) = f.d30.ok_or("func_00565D30 at the timer's end (fed)")?;
                    if extra > 0 {
                        for _ in 0..extra {
                            g.rand();
                        }
                        steps.push(Step::Fed(extra));
                    }
                    if let Some([a, b, c, d]) = times {
                        tr.set_times(a, b, c, d, g);
                        steps.push(Step::Roll);
                    }
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
            }
        }
    }
    Ok(p)
}

/// Lane S32: `Chance(c)` (seal_ai.cpp's inline: `Rfloat(0.0f, 1.0f) <= c` -- the Rfloat's `m_min + m_range *
/// (4.656613e-10f * (float)rand())`, `0 + 1 * x` being `x`): one draw.
pub fn chance(c: f32, g: &mut impl Rand) -> bool {
    let x = 4.656_613e-10f32 * g.rand() as f32;
    0.0f32 + 1.0f32 * x <= c
}

/// AttackTick's aim cone (`LerpW`, the weight's complement first): `(1 - t) a + t b`.
pub fn lerp_w(a: f32, b: f32, t: f32) -> f32 {
    (1.0 - t) * a + t * b
}

/// Lane S32: the firing path's tunings (OVL2, r0001): the aim cone `LerpW(data_00650288, data_00650280,
/// data_00650290)` (0.866, 0.99985, 0.75: the dot must reach ~0.9664), the pursuit's chance (the literal
/// 0.25: TARGET pushed when it comes up, PURSUE else) and func_00565D30's (0.5: BURST when it comes up,
/// AUTOFIRE else).
#[derive(Clone, Copy, Debug)]
pub struct GateConsts {
    pub cone: f32,
    pub target_chance: f32,
    pub burst_chance: f32,
}

impl GateConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<GateConsts> {
        let one = |va: u32| zsealetc.at(va, 4).and_then(|b| Some(f32::from_le_bytes(b.try_into().ok()?)));
        Some(GateConsts { cone: lerp_w(one(0x0065_0288)?, one(0x0065_0280)?, one(0x0065_0290)?), target_chance: 0.25, burst_chance: 0.5 })
    }
}

/// The states whose `CanPursue` answers false (ai_states.h: CAiSBreach 10, CAiSAction 11, CAiSFlee 15,
/// CAiSPathRecover 16, CAiSSuspended 18, CAiSShotAt 19, CAiSEvent 25, CAiSGrenade 27); CAiSScript (1)
/// answers `m_mode == GetAiAware() && m_60 >= 0.5` (OVL2 0x5F4090); every other the base's true.
pub const NO_PURSUE: [i32; 8] = [10, 11, 15, 16, 18, 19, 25, 27];

/// What the gate reads beyond the At line: the controller at PreTick's entry (the `p` line: the bits word at
/// 0x264 -- bit 1 `m_navyseal`, bits 16/17 --, the current state, `m_aware`, the place's cell, the node's
/// facing, the goal's kind), the stack the SEAL's last tick left (its `L` line), the script state's
/// CanPursue words (the push's `Q` line: `m_mode`, `m_60`, GetAiAware -- fed, read where the push asks) and
/// whether the SEAL stands in a region of kind 6 (`AiMaps.GetRegionTypeContainer(6, m_mapLocValid)`: the
/// caller's, over the AI maps).
#[derive(Clone, Copy, Debug)]
pub struct GateIn<'a> {
    pub p: &'a crate::ai::Group,
    pub stack: &'a [i32],
    pub script: Option<(i32, f32, i32)>,
    pub region6: bool,
}

/// The push the gate makes (`!func_0060F9A0 && !AiStateIs(TARGET) && !AiStateIs(PURSUE)` once it may attack).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Push {
    /// no push (the state TARGET or PURSUE already, or no attack)
    None,
    /// TARGET without a draw (staying, the state not pursuable, a Navy SEAL unaware)
    Target,
    /// the 0.25 chance: TARGET when it comes up, PURSUE else
    Chance,
}

/// The gate's answer: whether the AI may attack, the push, func_005658D0 (`fire`), the aim's dot (when fire)
/// and whether the tick reaches the trigger timer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    pub att: bool,
    pub push: Push,
    pub fire: bool,
    pub dot: Option<f32>,
    pub reached: bool,
}

/// The gate's negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct GateNeg {
    /// bit 16 (with 17 clear: the hold-fire) not read -- every SEAL may attack
    pub bit16_ignored: bool,
    /// the current state not read: the push made whatever the state
    pub top_ignored: bool,
    /// every state pursuable (CanPursue true)
    pub pursue_always: bool,
    /// the aim cone not tested: every dot passes
    pub cone_ignored: bool,
    /// the pursuit's chance 0.5
    pub target_half: bool,
    /// func_00565D30's chance read the other way (AUTOFIRE when it comes up)
    pub burst_inverted: bool,
}

/// CSealCtrlAi::AttackTick's firing path from `seal->SetWeaponState(1)` on (seal_ai.cpp, OVL2 0x563E10), after
/// the magazine's test: CanAttackTarget under the hold-fire (`!Bit16Only || target flag 0x400`, the target a
/// SEAL), the push of TARGET or PURSUE (`stay` -- func_00607830's broken hold, a sniper rifle, a region of kind
/// 6 for any but a Navy SEAL -- or the state not pursuable, escortees, a Navy SEAL unaware: TARGET; else the
/// 0.25 chance), func_005658D0 (a hold of flag 0x20 on top, a GOTO of flag 0x100 or a BREACH on the stack,
/// else the target's flag 0x800), the no-shoot test and the aim's dot (`SetGoalDir(4, target vec)` against
/// the node's facing) against the cone. Fed, and refused where they would matter: the turret
/// (func_0060F9A0: never, no SEAL here rides one), the target's kind (a SEAL: CanAttack's default arm), the
/// kit's sniper rifle (none), the escortees (none), the target's `m_noshoot` (clear) -- each a consistency
/// the record checks (a wrong one shows as a push or a dot the record lacks). Refused: a HOLD on top or a
/// GOTO on the stack (their flags are not traced), a script on top without the push's Q line.
pub fn gate(k: &GateConsts, i: &AttackIn, gi: &GateIn, neg: GateNeg) -> Result<Gate, &'static str> {
    let bits = gi.p.bits;
    let navy = i.navy;
    let bit16_only = bits >> 16 & 1 != 0 && bits >> 17 & 1 == 0 && !neg.bit16_ignored;
    let may = !bit16_only || i.tg.flags & 0x400 != 0;
    // CanAttackTarget: the target's kind -- a SEAL here (not a turret, not kind 4)
    let att = may;
    let top = gi.p.state;
    let mut push = Push::None;
    let mut fire = att;
    if att {
        if neg.top_ignored || (top != 26 && top != 12) {
            if top == 2 || gi.stack.first() == Some(&2) {
                return Err("a HOLD on top (func_00607830 reads its flags, not traced)");
            }
            // stay: the broken hold (no HOLD on top), a sniper rifle (none), a region of kind 6 (not a Navy SEAL)
            let stay = !navy && gi.region6;
            let can_pursue = neg.pursue_always
                || if top == 1 {
                    let (mode, m60, aware) = gi.script.ok_or("a script on top without its Q line")?;
                    mode == aware && m60 >= 0.5
                } else {
                    !NO_PURSUE.contains(&top)
                };
            let unaware = navy && gi.p.aware[0] == 0.0;
            push = if stay || !can_pursue || unaware { Push::Target } else { Push::Chance };
        }
        // func_005658D0 (the stack as the last tick left it: a push of TARGET or PURSUE adds neither kind)
        if gi.stack.iter().any(|&s| s == 8) {
            return Err("a GOTO on the stack (func_005658D0 reads its flags, not traced)");
        }
        fire = gi.stack.contains(&10) || i.tg.flags & 0x800 != 0;
    }
    if !fire {
        return Ok(Gate { att, push, fire, dot: None, reached: false });
    }
    // the no-shoot test (a SEAL's m_noshoot clear), the callout (no effect on the gate), the aim's dot
    let mut g = crate::goal::Goal { kind: gi.p.goal_type, ..Default::default() };
    let dot = crate::goal::set_goal_dir(&mut g, 4, Some(i.tg.vec), false, gi.p.face);
    let reached = neg.cone_ignored || !(dot < k.cone);
    Ok(Gate { att, push, fire, dot: Some(dot), reached })
}

/// The firing path's draws as a plan: the push's chance (ours), the callout's chance (fed: `m_5c8` and `m_770`
/// are not traced), the magazine found empty (fed), the timer reached, func_00565D30's 0.5 chance (ours) and
/// the times it set (`None`: nothing set; fed from its `Aw` line by the case -- the weapon's kind and the
/// target's range are not traced), its other draws (fed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FirePlan {
    pub target_chance: Option<f32>,
    pub callout: u32,
    pub empty_mag: bool,
    pub reached: bool,
    pub d30: Option<D30Plan>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D30Plan {
    pub chance: Option<f32>,
    pub fed: u32,
    pub times: Option<[f32; 4]>,
}

impl FirePlan {
    fn of_fed(f: &FireFed) -> FirePlan {
        FirePlan {
            target_chance: None,
            callout: f.pre,
            empty_mag: f.empty_mag,
            reached: f.reached,
            d30: f.d30.map(|(fed, times)| D30Plan { chance: None, fed, times }),
        }
    }
}

/// [`attack_tick`] on a [`FirePlan`]: the chances drawn here (`Step::Chance` with the answer).
pub fn attack_tick_plan(tr: &mut Trigger, i: &AttackIn, plan: Option<&FirePlan>, g: &mut impl Rand, steps: &mut Vec<Step>) -> Result<Path, &'static str> {
    let p = path(i);
    match p {
        Path::Spray => {}
        Path::NoFlag2 | Path::Lost | Path::NotHeld => {
            tr.roll(g);
            steps.push(Step::Roll);
        }
        Path::Fire => {
            let f = plan.ok_or("the firing path's gate (fed)")?;
            if f.empty_mag {
                // func_00565B80 before the gate
                tr.roll(g);
                steps.push(Step::Roll);
                return Ok(p);
            }
            if let Some(c) = f.target_chance {
                steps.push(Step::Chance(chance(c, g)));
            }
            if f.callout > 0 {
                for _ in 0..f.callout {
                    g.rand();
                }
                steps.push(Step::Fed(f.callout));
            }
            if f.reached {
                if i.fire_flags & 0x400_0000 != 0 && !(i.fire_timeout <= 3.0) {
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
                tr.m744 -= i.dt;
                if tr.m744 <= 0.0 {
                    let d = f.d30.ok_or("func_00565D30 at the timer's end (fed)")?;
                    if let Some(c) = d.chance {
                        steps.push(Step::Chance(chance(c, g)));
                    }
                    if d.fed > 0 {
                        for _ in 0..d.fed {
                            g.rand();
                        }
                        steps.push(Step::Fed(d.fed));
                    }
                    if let Some([a, b, c, dd]) = d.times {
                        tr.set_times(a, b, c, dd, g);
                        steps.push(Step::Roll);
                    }
                    tr.roll(g);
                    steps.push(Step::Roll);
                }
            }
        }
    }
    Ok(p)
}

/// A count of draws computed and fed (the mission lane's census: the AI's share of a window).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub ours: u64,
    pub fed: u64,
}

/// One `[ai] <id> At` line.
#[derive(Clone, Debug, PartialEq)]
pub struct AtLine {
    pub id: u32,
    pub i: AttackIn,
    pub before: Trigger,
    pub r: bool,
    pub spray_after: f32,
    pub after: Trigger,
    pub nd: u32,
}

fn six(t: &[&str]) -> Option<[f32; 6]> {
    let mut w = [0f32; 6];
    for (k, x) in w.iter_mut().enumerate() {
        *x = hexf(t.get(k)?)?;
    }
    Some(w)
}

fn after_kw<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    t.iter().position(|x| *x == k).map(|i| &t[i + 1..])
}

/// `<dT> <b> ss <x> nv <d> sp <f> ff <x> <f> tt <6> ck <f> tg <...> -> r <d> sp <f> ff <x> <f> tt <6> nd <n>`
/// (`t` after the `At`).
pub fn parse_at(id: u32, t: &[&str]) -> Option<AtLine> {
    let arrow = t.iter().position(|x| *x == "->")?;
    let (a, z) = (&t[..arrow], &t[arrow + 1..]);
    let ff = after_kw(a, "ff")?;
    let i = AttackIn {
        dt: hexf(a.first()?)?,
        b: *a.get(1)? == "1",
        ss: u32::from_str_radix(after_kw(a, "ss")?.first()?, 16).ok()?,
        navy: *after_kw(a, "nv")?.first()? == "1",
        spray: hexf(after_kw(a, "sp")?.first()?)?,
        fire_flags: u32::from_str_radix(ff.first()?, 16).ok()?,
        fire_timeout: hexf(ff.get(1)?)?,
        clock: hexf(after_kw(a, "ck")?.first()?)?,
        tg: Tg::parse(after_kw(a, "tg")?)?,
    };
    Some(AtLine {
        id,
        i,
        before: Trigger::from_words(six(after_kw(a, "tt")?)?),
        r: *after_kw(z, "r")?.first()? == "1",
        spray_after: hexf(after_kw(z, "sp")?.first()?)?,
        after: Trigger::from_words(six(after_kw(z, "tt")?)?),
        nd: after_kw(z, "nd")?.first()?.parse().ok()?,
    })
}

/// One `Ar` (func_00565B80) or `Aw` (func_00565D30) line: the words before and after, the draws inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubLine {
    pub id: u32,
    pub d30: bool,
    pub before: Trigger,
    pub after: Trigger,
    pub nd: u32,
    /// `Aw`'s fire mode after (GetCurFireMode: 2 BURST, 3 AUTOFIRE)
    pub fm: Option<i32>,
}

pub fn parse_sub(id: u32, d30: bool, t: &[&str]) -> Option<SubLine> {
    let arrow = t.iter().position(|x| *x == "->")?;
    Some(SubLine {
        id,
        d30,
        before: Trigger::from_words(six(after_kw(&t[..arrow], "tt")?)?),
        after: Trigger::from_words(six(after_kw(&t[arrow + 1..], "tt")?)?),
        nd: after_kw(&t[arrow + 1..], "nd")?.first()?.parse().ok()?,
        fm: after_kw(&t[arrow + 1..], "fm").and_then(|v| v.first()?.parse().ok()),
    })
}

/// The negative controls' switches.
#[derive(Clone, Copy, Debug, Default)]
pub struct Neg {
    /// the target's bit 9 (held) not read: the firing path let go as a target not held (the 3 s limit
    /// itself is invisible in the draws -- Lost and NotHeld both reset)
    pub held_ignored: bool,
    /// the timer not run down on the firing path
    pub no_rundown: bool,
    /// the trigger words not carried: each tick's from the record
    pub fed_words: bool,
    /// the rolls' fraction from the draw before (the stream one behind)
    pub draw_behind: bool,
    /// lane S32: the gate's own
    pub gate: GateNeg,
    /// lane S32: the constructor's two rolls taken one draw early (the window's 4th and 3rd from its end)
    pub ctor_early: bool,
}

/// Lane S32: what [`check_gate`] needs beyond the log -- the gate's tunings and the AI maps (the regions of
/// kind 6).
pub struct GateCtx<'a> {
    pub k: GateConsts,
    pub maps: &'a crate::aimap::AiMaps,
}

impl GateCtx<'_> {
    /// `AiMaps.GetRegionTypeContainer(6, loc)`: a region of kind 6 on any map holding the cell.
    pub fn region6(&self, word: u32) -> bool {
        let l = crate::aimap::Loc::from_word(word);
        self.maps.maps().any(|m| m.regions.iter().any(|r| r.kind == 6 && r.contains(l)))
    }
}

/// Lane S32: the firing path's gate held to the record (each Fire tick's gate computed, its draws ours).
#[derive(Clone, Debug, Default)]
pub struct GateReport {
    /// Fire ticks the gate ran on (the magazine's empty ones aside: fed), refused
    pub ticks: usize,
    pub refused: usize,
    pub refused_first: Option<String>,
    pub empty_mag: usize,
    /// the push: ticks whose push (none, TARGET, the chance) agrees with the record's Q lines; the chances
    /// drawn and those whose answer agrees with the state pushed
    pub push_same: usize,
    pub push_first_diff: Option<String>,
    pub chances: usize,
    pub chances_same: usize,
    pub chance_first_diff: Option<String>,
    /// the aim's dot: computed where fire, equal to the G line's bit for bit; a G line where the gate says
    /// none (or none where it says one)
    pub dots: usize,
    pub dots_same: usize,
    pub dot_first_diff: Option<String>,
    /// reached the timer: ours agreeing with the record's (m_744 moved, or func_00565D30 ran); ours reached
    pub reached_same: usize,
    pub reached: usize,
    pub reached_first_diff: Option<String>,
    /// the callout's chance (fed: m_5c8, m_770 untraced): ticks, draws
    pub callouts: usize,
    /// func_00565D30's 0.5 chance: drawn, its answer the record's fire mode
    pub burst_chances: usize,
    pub burst_same: usize,
    pub burst_first_diff: Option<String>,
    /// the regions of kind 6 met (a SEAL in one at a push)
    pub in_region6: usize,
    /// the pushes by kind (None, Target, Chance)
    pub pushes: std::collections::BTreeMap<String, usize>,
}

/// Held to a record: every draw line stepped from the seed (each the LCG's next: no draw left out of the
/// trace), every At line's path ours, its draws computed where the path is ours (the rolls, their values
/// from the stream at their place) and the trigger words after it ours, carried tick to tick per SEAL.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// draw lines, and those whose value was not the LCG's next
    pub draws: u64,
    pub stream_broken: u64,
    /// At lines; their draws computed (ours) and fed; the ticks whose words after agree
    pub ticks: usize,
    pub count: Count,
    pub words_same: usize,
    pub words_first_diff: Option<String>,
    /// the draw counts agreeing with the line's nd
    pub nd_same: usize,
    pub nd_first_diff: Option<String>,
    /// per path: ticks
    pub paths: std::collections::BTreeMap<String, usize>,
    /// ticks refused (a path not computed)
    pub refused: usize,
    pub refused_first: Option<String>,
    /// the words before a tick not ours (another writer: CTFireMode's trigger, ChooseWeapon elsewhere, the
    /// first tick): fed from the line
    pub words_fed: usize,
    pub words_fed_first: Option<String>,
    /// SEALs whose first tick found the constructor's Rfloats ([`Trigger::ai_params`]: the times ours,
    /// its two rolls at the SEAL's making not traced -- the words fed), and those that did not
    pub words_init: usize,
    pub words_init_other: usize,
    /// lane S32: SEALs whose first tick found all six words as the constructor left them, its two rolls
    /// computed at the SEAL's making ([`Trigger::ai_params`] on the draws before its first placement -- the
    /// `[ai] o <id> ffffffff` line: the window's third and second draws from its end, the last the making's
    /// one draw after SEAL_AI_PARAMS), and the first that did not; SEALs made with no window (fed)
    pub ctor_same: usize,
    pub ctor_first_diff: Option<String>,
    pub ctor_made: usize,
    pub ctor_missing: usize,
    /// firing ticks: reached the timer (fed), func_00565D30 at its end (fed choice)
    pub fire_reached: usize,
    pub fire_d30: usize,
    /// firing ticks that found the magazine empty (func_00565B80 inside: its `Ar` line -- fed)
    pub fire_empty: usize,
    /// per frame: the AI's draws inside AttackTick ours / fed (the mission lane's census)
    pub per_frame: Vec<(usize, Count)>,
    /// lane S32: the firing path's gate (with [`check_gate`])
    pub gate: GateReport,
}

/// Replay a record's stream and its At lines.
pub fn check(log: &str, neg: Neg) -> Report {
    check_gate(log, neg, None)
}

/// A SEAL's lines since its PreTick began (lane S32's gate): the `p` line, the `Q` pushes (kind, the script's
/// CanPursue words, the draws seen before it) and the `G` kind-4 calls (the direction, the dot's bits, the
/// draws seen before it); the stack its last `L` line left.
#[derive(Clone, Debug, Default)]
struct SealCtx {
    p: Option<crate::ai::Group>,
    stack: Option<Vec<i32>>,
    q: Vec<(i32, Option<(i32, f32, i32)>, u64)>,
    g4: Vec<([u32; 3], u32, u64)>,
}

/// The last `n <k> s <states>` group of an `L` line (the stack as func_00556370 left it).
fn l_stack(t: &[&str]) -> Option<Vec<i32>> {
    let i = t.iter().rposition(|x| *x == "s")?;
    if t.get(i.checked_sub(2)?) != Some(&"n") {
        return None;
    }
    let n: usize = t.get(i - 1)?.parse().ok()?;
    (0..n).map(|k| t.get(i + 1 + k)?.parse().ok()).collect()
}

/// [`check`] with the firing path's gate computed (lane S32) when `gate` is given: each Fire tick's push,
/// func_005658D0, the aim's dot and the timer's reach ours, the pursuit's and func_00565D30's chances drawn
/// here and held to the state pushed (`Q`) and the fire mode set (`Aw`'s `fm`).
pub fn check_gate(log: &str, neg: Neg, gate: Option<&GateCtx>) -> Report {
    let mut r = Report::default();
    let mut ctx: std::collections::BTreeMap<u32, SealCtx> = Default::default();
    // lane S32: the draws since the last first placement (the LCG before each; the last four kept) and the
    // constructor's words computed per SEAL
    let mut win: std::collections::VecDeque<Lcg> = Default::default();
    let mut made: std::collections::BTreeMap<u32, Trigger> = Default::default();
    let mut g = Lcg(0);
    // the draws since the last At line: (value, the LCG state before it)
    let mut pending: Vec<(i32, Lcg)> = Vec::new();
    let mut subs: Vec<(SubLine, usize)> = Vec::new();
    let mut words: std::collections::BTreeMap<u32, Trigger> = Default::default();
    let mut frame = 0usize;
    let mut cur = Count::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse::<u32>().ok()) {
                    g = Lcg::srand(s);
                }
                continue;
            }
            let Some(v) = t.last().and_then(|x| x.parse::<i32>().ok()) else { continue };
            let before = g;
            r.draws += 1;
            if g.rand() != v {
                r.stream_broken += 1;
                // re-sync is impossible from a value alone: keep stepping (every later value fails)
            }
            pending.push((v, before));
            win.push_back(before);
            if win.len() > 4 {
                win.pop_front();
            }
            if pending.len() > 4096 {
                pending.drain(..2048);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            if frame != 0 || cur != Count::default() {
                r.per_frame.push((frame, cur));
            }
            cur = Count::default();
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        // lane S32: a SEAL's first placement (`[ai] o <id> ffffffff ...`, CAiMaps::SetOccupied from no cell): its
        // making's draws end here -- SEAL_AI_PARAMS' trigger rolled on the window's third and second from its end
        if let Some(o) = rest.strip_prefix("o ") {
            let t: Vec<&str> = o.split_whitespace().collect();
            if t.get(1) == Some(&"ffffffff") {
                if let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) {
                    let k = if neg.ctor_early { 4 } else { 3 };
                    if win.len() >= k {
                        let mut st = win[win.len() - k];
                        made.entry(id).or_insert_with(|| Trigger::ai_params(&mut st));
                    }
                }
                win.clear();
            }
            continue;
        }
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
        match *kind {
            "p" => {
                let c = ctx.entry(id).or_default();
                c.p = crate::ai::group(&t[2..]);
                c.q.clear();
                c.g4.clear();
            }
            "L" => {
                if let Some(st) = l_stack(&t) {
                    ctx.entry(id).or_default().stack = Some(st);
                }
            }
            "Q" => {
                let Some(k) = t.get(2).and_then(|x| x.parse::<i32>().ok()) else { continue };
                let sc = after_kw(&t, "sc").and_then(|v| Some((v.get(1)?.parse().ok()?, hexf(v.get(2)?)?, v.get(3)?.parse().ok()?)));
                ctx.entry(id).or_default().q.push((k, sc, r.draws));
            }
            "G" if t.get(2) == Some(&"4") => {
                let dir = (|| Some([hexf(t.get(4)?)?.to_bits(), hexf(t.get(5)?)?.to_bits(), hexf(t.get(6)?)?.to_bits()]))();
                let dot = after_kw(&t, "dot").and_then(|v| hexf(v.first()?));
                if let (Some(dir), Some(dot)) = (dir, dot) {
                    ctx.entry(id).or_default().g4.push((dir, dot.to_bits(), r.draws));
                }
            }
            "Ar" | "Aw" => {
                if let Some(s) = parse_sub(id, *kind == "Aw", &t[2..]) {
                    subs.push((s, pending.len()));
                }
            }
            "At" => {
                let Some(at) = parse_at(id, &t[2..]) else { continue };
                r.ticks += 1;
                let nd = at.nd as usize;
                let inside: Vec<(i32, Lcg)> = pending[pending.len().saturating_sub(nd)..].to_vec();
                let start = pending.len().saturating_sub(nd);
                let mine: Vec<(SubLine, usize)> = std::mem::take(&mut subs).into_iter().filter(|s| s.0.id == id).collect();
                pending.clear();
                let mut i = at.i;
                if neg.held_ignored {
                    i.tg.flags &= !0x200;
                }
                let p = path(&i);
                *r.paths.entry(format!("{p:?}")).or_default() += 1;
                let mut tr = match words.get(&id) {
                    Some(w) if !neg.fed_words => *w,
                    Some(_) => at.before,
                    None => {
                        let k = Trigger::ai_params(&mut Lcg(0));
                        if k.t734 == at.before.t734 && k.t73c == at.before.t73c {
                            r.words_init += 1;
                        } else {
                            r.words_init_other += 1;
                        }
                        // lane S32: the two rolls computed at the making
                        match made.get(&id) {
                            Some(m) => {
                                r.ctor_made += 1;
                                if m.same(&at.before) {
                                    r.ctor_same += 1;
                                    *m
                                } else {
                                    if r.ctor_first_diff.is_none() {
                                        r.ctor_first_diff = Some(format!("seal {id}: ours {m:?}, the first tick's {:?}", at.before));
                                    }
                                    at.before
                                }
                            }
                            None => {
                                r.ctor_missing += 1;
                                at.before
                            }
                        }
                    }
                };
                if !tr.same(&at.before) {
                    r.words_fed += 1;
                    if r.words_fed_first.is_none() {
                        r.words_fed_first = Some(format!("frame {frame} seal {id}: ours {tr:?}, the line's {:?}", at.before));
                    }
                    tr = at.before;
                }
                // the firing path's fed part, from the record: reached the timer when m_744 moved; the draws
                // before it all the tick's but the computed ones (func_00565D30's choice from its Aw line)
                let d30 = mine.iter().find(|s| s.0.d30);
                let fire = (p == Path::Fire).then(|| {
                    let reached = at.after.m744.to_bits() != at.before.m744.to_bits() || d30.is_some();
                    let d30f = d30.map(|(s, _)| {
                        let set = s.after.t734 != s.before.t734 || s.after.t73c != s.before.t73c || s.after.m744.to_bits() != s.before.m744.to_bits();
                        let times = set.then_some([s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]]);
                        let own = times.map_or(0, |_| roll_draws(s.after.t734) + roll_draws(s.after.t73c));
                        (s.nd.saturating_sub(own), times)
                    });
                    let empty = mine.iter().any(|s| !s.0.d30);
                    (reached && !empty, d30f, empty)
                });
                // the computed draws' count first (a dry run on a counter), so the fed part before them is
                // the rest of the tick's
                struct Counter(u32);
                impl Rand for Counter {
                    fn rand(&mut self) -> i32 {
                        self.0 += 1;
                        0
                    }
                }
                let fed_of = |reached: bool, d30f: Option<(u32, Option<[f32; 4]>)>, empty_mag: bool| -> Option<FireFed> {
                    let mut c = Counter(0);
                    let mut t2 = tr;
                    let ff = FireFed { reached, pre: 0, empty_mag, d30: d30f };
                    let mut st = Vec::new();
                    attack_tick(&mut t2, &i, Some(&ff), &mut c, &mut st).ok()?;
                    Some(FireFed { pre: (at.nd).checked_sub(c.0)?, ..ff })
                };
                let ff = match fire {
                    Some((reached, d30f, empty)) => match fed_of(reached, d30f, empty) {
                        Some(f) => Some(f),
                        None => {
                            r.refused += 1;
                            if r.refused_first.is_none() {
                                r.refused_first = Some(format!("frame {frame} seal {id}: the firing path's draws more than the line's {}", at.nd));
                            }
                            words.insert(id, at.after);
                            continue;
                        }
                    },
                    None => None,
                };
                if let Some(f) = &ff {
                    r.fire_reached += usize::from(f.reached);
                    r.fire_d30 += usize::from(f.d30.is_some());
                    r.fire_empty += usize::from(f.empty_mag);
                }
                // the stream as it stood before the tick's first draw
                let mut gg = match inside.first() {
                    Some((_, s)) => *s,
                    None => g,
                };
                if neg.draw_behind {
                    // one draw early: the state before the tick's first draw stepped back is not
                    // recoverable, so step one ahead instead (the fraction from the next draw)
                    gg.rand();
                }
                let mut steps = Vec::new();
                let mut tr2 = tr;
                if neg.no_rundown && p == Path::Fire {
                    tr2.m744 += i.dt;
                }
                // lane S32: the firing path's gate computed (the record's FireFed kept for the comparison)
                let mut plan = ff.as_ref().map(FirePlan::of_fed);
                let mut checks: Option<(Gate, Option<i32>, Option<i32>)> = None;
                if let (Some(gc), Some(f), Path::Fire) = (gate, ff.as_ref(), p) {
                    let c = ctx.entry(id).or_default();
                    let s0 = r.draws - u64::from(at.nd);
                    if f.empty_mag {
                        r.gate.empty_mag += 1;
                    } else {
                        r.gate.ticks += 1;
                        let res = (|| -> Result<(FirePlan, Gate, Option<i32>, Option<i32>), String> {
                            let pl = c.p.as_ref().ok_or("no p line")?;
                            let stack = c.stack.clone().unwrap_or_default();
                            // the push's Q line: the last of TARGET or PURSUE since PreTick began
                            let q = c.q.iter().rev().find(|q| q.0 == 26 || q.0 == 12).copied();
                            let reg6 = gc.region6(pl.here);
                            let gi = GateIn { p: pl, stack: &stack, script: q.and_then(|q| q.1), region6: reg6 };
                            let gt = self::gate(&gc.k, &i, &gi, neg.gate).map_err(|e| e.to_string())?;
                            if reg6 && gt.push != Push::None {
                                r.gate.in_region6 += 1;
                            }
                            let vec = i.tg.vec.map(f32::to_bits);
                            let g4 = c.g4.iter().rev().find(|g| g.0 == vec).copied();
                            // draws before the dot (the record's): the push's chance and the callout's
                            let pre = g4.map(|g| g.2.saturating_sub(s0));
                            let push_draws = u64::from(gt.push == Push::Chance);
                            let callout = match pre {
                                Some(n) if n >= push_draws => (n - push_draws) as u32,
                                Some(n) => return Err(format!("{n} draws before the dot, the push's chance {push_draws}")),
                                None => 0,
                            };
                            let tc = if neg.gate.target_half { 0.5 } else { gc.k.target_chance };
                            let d30 = d30.map(|(s, _)| {
                                let near = [s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]] == [0.5, 1.0, 0.5, 0.5];
                                let set = s.after.t734 != s.before.t734 || s.after.t73c != s.before.t73c || s.after.m744.to_bits() != s.before.m744.to_bits();
                                let times = set.then_some([s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]]);
                                // the chance: no Navy SEAL, the target within reach (the near case's times), the
                                // weapon's most not BURST (fed: the kit untraced -- M51's enemies' rifles)
                                let ch = (near && !i.navy).then_some(gc.k.burst_chance);
                                let own = u32::from(ch.is_some()) + times.map_or(0, |t| roll_draws([t[0], t[1]]) + roll_draws([t[2], t[3]]));
                                D30Plan { chance: ch, fed: s.nd.saturating_sub(own), times }
                            });
                            let plan = FirePlan { target_chance: (gt.push == Push::Chance).then_some(tc), callout, empty_mag: false, reached: gt.reached, d30: if gt.reached { d30 } else { None } };
                            let qk = q.map(|q| q.0);
                            Ok((plan, gt, qk, g4.map(|g| g.1 as i32)))
                        })();
                        match res {
                            Ok((pl, gt, qk, gdot)) => {
                                r.gate.callouts += usize::from(pl.callout > 0);
                                *r.gate.pushes.entry(format!("{:?}", gt.push)).or_default() += 1;
                                // the dot
                                match (gt.dot, gdot) {
                                    (Some(d), Some(gd)) => {
                                        r.gate.dots += 1;
                                        if d.to_bits() == gd as u32 {
                                            r.gate.dots_same += 1;
                                        } else if r.gate.dot_first_diff.is_none() {
                                            r.gate.dot_first_diff = Some(format!("frame {frame} seal {id}: ours {d}, the G line's {}", f32::from_bits(gd as u32)));
                                        }
                                    }
                                    (None, None) => {}
                                    (a, b) => {
                                        r.gate.dots += 1;
                                        if r.gate.dot_first_diff.is_none() {
                                            r.gate.dot_first_diff = Some(format!("frame {frame} seal {id}: the dot ours {a:?}, the G line {b:?} (gate {gt:?})"));
                                        }
                                    }
                                }
                                // reached
                                if pl.reached {
                                    r.gate.reached += 1;
                                }
                                if pl.reached == f.reached {
                                    r.gate.reached_same += 1;
                                } else if r.gate.reached_first_diff.is_none() {
                                    r.gate.reached_first_diff = Some(format!("frame {frame} seal {id}: reached ours {}, the record's {} (gate {gt:?})", pl.reached, f.reached));
                                }
                                checks = Some((gt, qk, d30.and_then(|s| s.0.fm)));
                                plan = Some(pl);
                            }
                            Err(e) => {
                                r.gate.refused += 1;
                                if r.gate.refused_first.is_none() {
                                    r.gate.refused_first = Some(format!("frame {frame} seal {id}: {e}"));
                                }
                            }
                        }
                    }
                }
                match attack_tick_plan(&mut tr2, &i, plan.as_ref(), &mut gg, &mut steps) {
                    Ok(_) => {
                        let mut n = 0u32;
                        let mut ours = 0u32;
                        let mut fed = 0u32;
                        for s in &steps {
                            match s {
                                Step::Fed(k) => {
                                    n += k;
                                    fed += k;
                                }
                                Step::Roll => {
                                    let k = tr2.roll_draws();
                                    n += k;
                                    ours += k;
                                }
                                Step::Chance(_) => {
                                    n += 1;
                                    ours += 1;
                                }
                            }
                        }
                        // lane S32: the chances' answers against the record -- the pursuit's against the state
                        // pushed (TARGET 26 when it came up, PURSUE 12 else), func_00565D30's against the fire
                        // mode it left (BURST 2, AUTOFIRE 3); a push ours where the record has none, or none
                        // where it has one
                        if let Some((gt, qk, fm)) = checks {
                            let mut chances = steps.iter().filter_map(|s| if let Step::Chance(h) = s { Some(*h) } else { None });
                            let push_hit = (gt.push == Push::Chance).then(|| chances.next()).flatten();
                            let burst_hit = chances.next();
                            let want = match gt.push {
                                Push::None => None,
                                Push::Target => Some(26),
                                Push::Chance => Some(if push_hit == Some(true) { 26 } else { 12 }),
                            };
                            if want == qk {
                                r.gate.push_same += 1;
                            } else if r.gate.push_first_diff.is_none() {
                                r.gate.push_first_diff = Some(format!("frame {frame} seal {id}: push ours {:?} -> {want:?}, the record's Q {qk:?} (top {})", gt.push, ctx.get(&id).and_then(|c| c.p.as_ref()).map_or(-1, |p| p.state)));
                            }
                            if let Some(h) = push_hit {
                                r.gate.chances += 1;
                                if Some(if h { 26 } else { 12 }) == qk {
                                    r.gate.chances_same += 1;
                                } else if r.gate.chance_first_diff.is_none() {
                                    r.gate.chance_first_diff = Some(format!("frame {frame} seal {id}: the chance came up {h}, the record pushed {qk:?}"));
                                }
                            }
                            if let Some(h) = burst_hit {
                                r.gate.burst_chances += 1;
                                let h = h != neg.gate.burst_inverted;
                                if Some(if h { 2 } else { 3 }) == fm {
                                    r.gate.burst_same += 1;
                                } else if r.gate.burst_first_diff.is_none() {
                                    r.gate.burst_first_diff = Some(format!("frame {frame} seal {id}: the 0.5 chance came up {h}, the fire mode {fm:?}"));
                                }
                            }
                        }
                        // the spray's ammunition test is not modelled: a spraying tick with draws refuses
                        if p == Path::Spray && at.nd != 0 {
                            r.refused += 1;
                            if r.refused_first.is_none() {
                                r.refused_first = Some(format!("frame {frame} seal {id}: spraying with {} draws", at.nd));
                            }
                            words.insert(id, at.after);
                            continue;
                        }
                        if n == at.nd {
                            r.nd_same += 1;
                        } else if r.nd_first_diff.is_none() {
                            r.nd_first_diff = Some(format!("frame {frame} seal {id} ({p:?}): {n} draws ours, the line's {} ({steps:?})", at.nd));
                        }
                        r.count.ours += u64::from(ours);
                        r.count.fed += u64::from(fed);
                        cur.ours += u64::from(ours);
                        cur.fed += u64::from(fed);
                        if tr2.same(&at.after) {
                            r.words_same += 1;
                        } else if r.words_first_diff.is_none() {
                            r.words_first_diff = Some(format!(
                                "frame {frame} seal {id} ({p:?}, {steps:?}, start {start}): ours {tr2:?}, the line's {:?} (before {:?})",
                                at.after, at.before
                            ));
                        }
                        words.insert(id, tr2);
                    }
                    Err(e) => {
                        r.refused += 1;
                        if r.refused_first.is_none() {
                            r.refused_first = Some(format!("frame {frame} seal {id}: {e}"));
                        }
                        words.insert(id, at.after);
                    }
                }
            }
            _ => {}
        }
    }
    r.per_frame.push((frame, cur));
    r
}

/// The look's draws (lane S17's `sim::goal`: SetDefaultLookParams' Rfloat and CAiTimer::Period rolls under
/// the look setters, ClearLook's): every outermost look call that drew, run through [`crate::goal::look_call`]
/// on the record's draws -- ours when the model takes exactly the line's draws and leaves the line's look
/// words, else fed.
#[derive(Clone, Debug, Default)]
pub struct LookCount {
    pub calls: usize,
    pub calls_same: usize,
    pub count: Count,
    pub first_diff: Option<String>,
}

pub fn look_draws(rec: &crate::goal::GoalRecord, k: &crate::goal::LookConsts) -> LookCount {
    use crate::goal::{Call, Draws};
    let mut r = LookCount::default();
    for c in &rec.calls {
        let Call::Look { op, look, before, after, draws, .. } = &c.call else { continue };
        if c.depth != 0 || draws.is_empty() {
            continue;
        }
        r.calls += 1;
        let mut l = *before;
        let mut d = Draws { v: draws, used: 0 };
        let ok = crate::goal::look_call(&mut l, k, *look, op, &mut d).is_ok() && d.used == draws.len() && l.words() == after.words();
        if ok {
            r.calls_same += 1;
            r.count.ours += draws.len() as u64;
        } else {
            r.count.fed += draws.len() as u64;
            if r.first_diff.is_none() {
                r.first_diff = Some(format!("frame {} seal {}: {op:?} took {} of {} draws", c.frame, c.id, d.used, draws.len()));
            }
        }
    }
    r
}
