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
//! Lane S34, on records with socom-port lane S34's lines (`At`'s `co`/`tga`, `Aw`'s case, `Ag`, `W 1`'s inputs and
//! `Wx`): the grenade callout ([`callout`]: its block and its `Chance(0.5 * training)`) and func_00565D30's case
//! ([`d30_case`]: the times, the mode, the chance -- ChooseWeapon's call, before the aim's G line, as well as the
//! timer's) computed; beside AttackTick, SensorPreTick's own callout ([`sensor_callout`]) and OnSetTargetVisible's
//! react test ([`react`]: its 0.25 chance, the refusal when it does not come up) in [`check_sensors`]; and the
//! mission lane's API [`frame_draws`] (each frame's AttackTick draws, ours and fed, each tick's place in the stream).
//! Still fed there: func_00565110's own draws (none seen), a HOLD on top (func_00607830's flags), a spray's
//! ammunition test. Lane S36, on records with the `At` line's `st` and `am` groups (socom-port lane S36): the HOLD on
//! top computed (func_00607830's broken hold, func_005658D0's HOLD 0x20 and GOTO 0x100, [`StackHead`]), the push
//! over a prone SEAL's HOLD drawing its signal's stance delay ([`Step::Draw`]), and the spray stopped by an empty
//! item going on ([`AttackIn::ammo`]); on records without them those ticks still refuse (s29-meet{C,D}: 2 fed).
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
    /// lane S36: the stack at entry (socom-port lane S36's `st`): its current state's kind and `m_flags`, and whether
    /// a GOTO (8) on it holds flag 0x100 (the first found from the top, as CAiStateStack::Find); `None` on records
    /// without the group
    pub st: Option<StackHead>,
    /// lane S36: the item in hand's ammunition (`am`: CZKit::CurItemHasAmmo, func_005659E0's test)
    pub ammo: Option<bool>,
    /// the game clock and the AI's target
    pub clock: f32,
    pub tg: Tg,
}

/// Lane S36: what AttackTick's two flag readers take of the stack (the `At` line's `st` group).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StackHead {
    /// the current state's kind and `m_flags` (none: (-1, 0))
    pub top: (i32, u32),
    /// a GOTO on the stack with flag 0x100 (func_005658D0's HasKind8Flag100)
    pub goto100: bool,
}

impl StackHead {
    /// func_00607830: the current state a HOLD with flag 0x20 or 0x80 (HoldBroken)
    pub fn hold_broken(&self) -> bool {
        self.top.0 == 2 && self.top.1 & 0xa0 != 0
    }
    /// func_005658D0's InKind2Flag20: the current state a HOLD with flag 0x20
    pub fn hold20(&self) -> bool {
        self.top.0 == 2 && self.top.1 & 0x20 != 0
    }
    /// `st <n> <kind> <flags hex>...` (front first)
    pub fn parse(t: &[&str]) -> Option<StackHead> {
        let n: usize = t.first()?.parse().ok()?;
        let mut h = StackHead { top: (-1, 0), goto100: false };
        let mut goto_seen = false;
        for k in 0..n {
            let kind: i32 = t.get(1 + 2 * k)?.parse().ok()?;
            let flags = u32::from_str_radix(t.get(2 + 2 * k)?, 16).ok()?;
            if k == 0 {
                h.top = (kind, flags);
            }
            if kind == 8 && !goto_seen {
                goto_seen = true;
                h.goto100 = flags & 0x100 != 0;
            }
        }
        Some(h)
    }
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
    // (lane S36: func_005659E0 with the item in hand empty stops the spray and the tick goes on)
    if !i.navy && i.spray > 0.0 && i.ammo != Some(false) {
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
    /// lane S34: func_00565D30 from ChooseWeapon (the weapon changed before the magazine's test: its `Aw` line
    /// before the aim's `G` line) -- as `d30`, first of the firing path's draws
    pub choose: Option<(u32, Option<[f32; 4]>)>,
}

/// One AttackTick's draws, in order: `Fed(n)` draws not modelled, `Roll` one roll of the two Rfloats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Fed(u32),
    Roll,
    /// lane S32: one `Chance(c)` (an Rfloat(0, 1) at or under the chance): its draw ours, the answer kept
    Chance(bool),
    /// lane S36: one draw ours whose value this side does not use (CAiSHold::OnSignal(2)'s stance delay)
    Draw,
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
            if let Some((extra, times)) = f.choose {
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
            }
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
///
/// Lane S34: the grenade callout's (AttackTick's, before the aim's dot): the wait since the last
/// (`data_0064FF80`, compared with the clock less `m_770`) and the chance's factor (`data_00650278`, times
/// `m_aiParams.training`).
#[derive(Clone, Copy, Debug)]
pub struct GateConsts {
    pub cone: f32,
    pub target_chance: f32,
    pub burst_chance: f32,
    pub grenade_wait: f32,
    pub callout_chance: f32,
    /// lane ai19: ChooseWeapon's accuracy floor (`data_00650270`: AttackTick chooses when the item in hand is empty
    /// or its GetWeaponAccuracy at the target's range is under it)
    pub choose_below: f32,
    /// lane ai22: m_dicipline's words -- AttackTick's shot multiplies it by `data_0064FE28`; CSealCtrlAi::Tick's DecayTick
    /// takes it back toward its goal 1 (linear, the constructor's CAiDecay) at `data_00650038` (`data_00650040` a Navy SEAL's)
    pub dicipline_shot: f32,
    pub dicipline_rate: [f32; 2],
    /// lane n50: CSealCtrlAi::OnWeaponHit's enemy arm multiplies m_dicipline by `data_0064FE20`
    pub dicipline_hit: f32,
}

impl GateConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<GateConsts> {
        let one = |va: u32| zsealetc.at(va, 4).and_then(|b| Some(f32::from_le_bytes(b.try_into().ok()?)));
        Some(GateConsts {
            cone: lerp_w(one(0x0065_0288)?, one(0x0065_0280)?, one(0x0065_0290)?),
            target_chance: 0.25,
            burst_chance: 0.5,
            grenade_wait: one(0x0064_FF80)?,
            callout_chance: one(0x0065_0278)?,
            choose_below: one(0x0065_0270)?,
            dicipline_shot: one(0x0064_FE28)?,
            dicipline_rate: [one(0x0065_0038)?, one(0x0065_0040)?],
            dicipline_hit: one(0x0064_FE20)?,
        })
    }
}

/// Lane ai26: func_00565110's grenade table (`data_00650210`, OVL2: eight `{EQUIP_ITEM, min, max}` -- the target's
/// squared range bounds) and func_00572190's wait (`data_00650000`).
#[derive(Clone, Copy, Debug)]
pub struct GrenadeConsts {
    pub table: [(i32, f32, f32); 8],
    pub busy_wait: f32,
}

impl GrenadeConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<GrenadeConsts> {
        let w = |va: u32| zsealetc.at(va, 4).and_then(|b| Some(u32::from_le_bytes(b.try_into().ok()?)));
        let mut table = [(0, 0.0, 0.0); 8];
        for (i, t) in table.iter_mut().enumerate() {
            let a = 0x0065_0210 + 12 * i as u32;
            *t = (w(a)? as i32, f32::from_bits(w(a + 4)?), f32::from_bits(w(a + 8)?));
        }
        Some(GrenadeConsts { table, busy_wait: f32::from_bits(w(0x0065_0000)?) })
    }
}

/// Lane ai26: func_00565110(ai, EQUIP_NONE, target, 0) (seal_ai.cpp, OVL2 0x565110) -- the callouts' call -- as far as
/// it goes without a throw: not within the wait of `m_770` (the clock less it), func_00572190 (not a Navy SEAL: within
/// `data_00650000` of `m_40c`, or state 28 on top: busy -- false); the target a team mate: false; `noshoot`: item 123
/// asked -- refused (its rounds and throw); a Navy SEAL: false; else the table's first entry whose squared ranges hold
/// the target's `m_distSq` with the SEAL holding a round (`rounds`: HasGrenadeRounds(item, 1)) -- its throw's reach
/// (func_00565460) and the throw (func_00564D20) refused; none: false.
#[allow(clippy::too_many_arguments)]
pub fn grenade_choice(k: &GrenadeConsts, wait: f32, clock: f32, m770: f32, m40c: f32, top: Option<i32>, navy: bool, friend: bool, noshoot: bool, dist_sq: f32, rounds: &dyn Fn(i32) -> bool) -> Result<bool, String> {
    let since = clock - m770;
    let busy = !navy && (clock - m40c < k.busy_wait || top == Some(28));
    if !(since > wait) || busy {
        return Ok(false);
    }
    if friend {
        return Ok(false);
    }
    if noshoot {
        return Err("func_00565110: item 123 at a target not to be shot (its rounds and throw) not live".into());
    }
    if navy {
        return Ok(false);
    }
    for &(item, min, max) in &k.table {
        if dist_sq >= min && dist_sq <= max && rounds(item) {
            return Err(format!("func_00565110: grenade {item} in reach with a round -- func_00565460 (the throw's reach) and func_00564D20 (the throw) not live"));
        }
    }
    Ok(false)
}

/// Lane S34: the grenade callout's inputs at AttackTick's entry (the `At` line's `co` group): `m_5c8` (the
/// time since the alertness's band changed), `m_770` (the last grenade's clock), `m_aiParams.training` and
/// `data_0066B218` (the chance overridden).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Callout {
    pub m5c8: f32,
    pub m770: f32,
    pub training: f32,
    pub forced: bool,
}

/// AttackTick's callout block (seal_ai.cpp, after the no-shoot test, before the aim's dot): not a Navy SEAL,
/// `m_5c8` at 3 or more, the clock past `m_770` by more than the wait -- then `data_0066B218 ||
/// Chance(data_00650278 * training)` (one draw unless forced; func_00565110 when it holds) and `m_770` the
/// clock. `Some(chance)` when the block runs (`None` inside: forced, no draw), `None` when it does not.
pub fn callout(k: &GateConsts, i: &AttackIn, c: &Callout) -> Option<Option<f32>> {
    let runs = !i.navy && !(c.m5c8 < 3.0) && !(i.clock - c.m770 <= k.grenade_wait);
    runs.then(|| (!c.forced).then_some(k.callout_chance * c.training))
}

/// FIREMODE (zweapon.h).
pub const SINGLE: i32 = 1;
pub const BURST: i32 = 2;
pub const AUTOFIRE: i32 = 3;

/// Lane S34: func_00565D30's inputs at its entry (the `Aw` line's `wi`, `er`, `va`, `ds` and `nv` groups): the
/// current weapon's GetIDType and `m_maxfiremode`, the fire mode before, its `m_ai_params` ranges, whether the
/// target is valid (func_0060A850), the target's `m_distSq`, `m_dist` and flags (bit 0: the range cached),
/// IsNavySeal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D30Case {
    pub id: i32,
    pub max_mode: i32,
    pub mode0: i32,
    pub min_range: f32,
    pub max_range: f32,
    pub valid: bool,
    pub dist_sq: f32,
    pub dist: f32,
    pub tflags: u32,
    pub navy: bool,
}

/// What func_00565D30 decides: nothing (no valid target), times and a mode outright, or the even chance
/// between BURST and AUTOFIRE (the same times).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum D30Choice {
    None,
    Fixed([f32; 4], i32),
    Chance([f32; 4]),
}

/// func_00565D30's negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct D30Neg {
    /// the weapon's kind not read: every weapon takes the range's arm
    pub kind_ignored: bool,
    /// the target's range read as its square (`m_distSq`, neither the cache nor the root)
    pub range_squared: bool,
}

/// func_00565D30 (seal_ai.cpp, OVL2 0x565D30): with a valid target, a pistol (kind 4) or a weapon of one mode
/// by its kind -- 101 (1, 2, 0.15, 0.35), 4 (0.15, 1.15, 0.25, 0.25), 81 (1, 2, 0.25, 0.25), else (8, 0, 0.1,
/// 0) -- in SINGLE; else beyond 1.2 of the weapon's effective range (`CAiWepHint::GetWeaponEffectiveRange`:
/// `0.5 * (max + min)`; the target's GetRange: the cached `m_dist` or `sqrtf(m_distSq)`) SINGLE at (0.15,
/// 1.15, 0.15, 0.099999994); a Navy SEAL or a weapon whose most is BURST: BURST at (0.5, 1, 0.5, 0.5); else
/// `Chance(0.5)` between BURST and AUTOFIRE at those times.
pub fn d30_case(c: &D30Case, neg: D30Neg) -> D30Choice {
    if !c.valid {
        return D30Choice::None;
    }
    if !neg.kind_ignored && (c.id == 4 || c.max_mode < BURST) {
        let t = match c.id {
            101 => [1.0, 2.0, 0.15, 0.35],
            4 => [0.15, 1.15, 0.25, 0.25],
            81 => [1.0, 2.0, 0.25, 0.25],
            _ => [8.0, 0.0, 0.1, 0.0],
        };
        return D30Choice::Fixed(t, SINGLE);
    }
    let mut er = 0.5f32;
    er *= c.max_range + c.min_range;
    let range = if neg.range_squared {
        c.dist_sq
    } else if c.tflags & 1 != 0 {
        c.dist
    } else {
        c.dist_sq.sqrt()
    };
    let reach = 1.2f32 * er;
    if !(range <= reach) {
        return D30Choice::Fixed([0.15, 1.15, 0.15, 0.099_999_994], SINGLE);
    }
    let t = [0.5, 1.0, 0.5, 0.5];
    if c.navy || c.max_mode == BURST {
        D30Choice::Fixed(t, BURST)
    } else {
        D30Choice::Chance(t)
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
    /// lane S34: the callout's wait since the last grenade not read (the block runs once `m_5c8` reaches 3)
    pub callout_wait_ignored: bool,
    /// lane S34: func_00565D30's case
    pub d30: D30Neg,
    /// lane S36: the stack's flags not read (func_00607830's broken hold, func_005658D0's HOLD 0x20 and GOTO 0x100)
    pub hold_ignored: bool,
    /// lane S36: the spray's ammunition not read (an empty item sprays on)
    pub ammo_ignored: bool,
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
            // stay: func_00607830's broken hold (lane S36: the current state's flags, the `st` group), a sniper rifle
            // (none), a region of kind 6 (not a Navy SEAL)
            let broken = match i.st {
                Some(h) if !neg.hold_ignored => h.hold_broken(),
                Some(_) => false,
                None if top == 2 || gi.stack.first() == Some(&2) => {
                    return Err("a HOLD on top (func_00607830 reads its flags, not traced)");
                }
                None => false,
            };
            let stay = broken || (!navy && gi.region6);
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
        // (lane S36: the current state a HOLD of flag 0x20, a GOTO of flag 0x100 -- the `st` group)
        let (hold20, goto100) = match i.st {
            Some(h) if !neg.hold_ignored => (h.hold20(), h.goto100),
            Some(_) => (false, false),
            None if gi.stack.iter().any(|&s| s == 8) || top == 2 => {
                return Err("a GOTO on the stack or a HOLD on top (func_005658D0 reads its flags, not traced)");
            }
            None => (false, false),
        };
        fire = hold20 || goto100 || gi.stack.contains(&10) || i.tg.flags & 0x800 != 0;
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
    /// lane S36: the push covers a HOLD with the SEAL prone (CAiSHold::OnSignal(2)'s ChangeStanceDelayed: one draw,
    /// ours -- [`Step::Draw`]), after the push's chance
    pub hold_signal: bool,
    /// lane S34: the callout's chance (ours: drawn before `callout`'s fed draws -- func_00565110's when it
    /// came up)
    pub callout_chance: Option<f32>,
    pub callout: u32,
    pub empty_mag: bool,
    pub reached: bool,
    pub d30: Option<D30Plan>,
    /// lane S34: ChooseWeapon's func_00565D30 (first of the path's draws)
    pub choose: Option<D30Plan>,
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
            hold_signal: false,
            callout_chance: None,
            callout: f.pre,
            empty_mag: f.empty_mag,
            reached: f.reached,
            d30: f.d30.map(|(fed, times)| D30Plan { chance: None, fed, times }),
            choose: f.choose.map(|(fed, times)| D30Plan { chance: None, fed, times }),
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
            if let Some(d) = f.choose {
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
            }
            if f.empty_mag {
                // func_00565B80 before the gate
                tr.roll(g);
                steps.push(Step::Roll);
                return Ok(p);
            }
            if let Some(c) = f.target_chance {
                steps.push(Step::Chance(chance(c, g)));
            }
            if f.hold_signal {
                g.rand();
                steps.push(Step::Draw);
            }
            if let Some(c) = f.callout_chance {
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
    /// lane S34: the callout's inputs (`co`, before `ck`) and `m_770` after the tick (`co` after the six)
    pub co: Option<Callout>,
    pub co_after: Option<f32>,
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
        st: after_kw(a, "st").and_then(StackHead::parse),
        ammo: after_kw(a, "am").and_then(|v| Some(*v.first()? == "1")),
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
        co: after_kw(a, "co").and_then(|v| {
            Some(Callout { m5c8: hexf(v.first()?)?, m770: hexf(v.get(1)?)?, training: hexf(v.get(2)?)?, forced: *v.get(3)? != "0" })
        }),
        co_after: after_kw(z, "co").and_then(|v| hexf(v.first()?)),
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
    /// lane S34: `Aw`'s case inputs (`wi er va ds nv`)
    pub case: Option<D30Case>,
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
        case: (|| {
            let z = &t[arrow + 1..];
            let wi = after_kw(z, "wi")?;
            let er = after_kw(z, "er")?;
            let ds = after_kw(z, "ds")?;
            Some(D30Case {
                id: wi.first()?.parse().ok()?,
                max_mode: wi.get(1)?.parse().ok()?,
                mode0: wi.get(2)?.parse().ok()?,
                min_range: hexf(er.first()?)?,
                max_range: hexf(er.get(1)?)?,
                valid: *after_kw(z, "va")?.first()? == "1",
                dist_sq: hexf(ds.first()?)?,
                dist: hexf(ds.get(1)?)?,
                tflags: u32::from_str_radix(ds.get(2)?, 16).ok()?,
                navy: *after_kw(z, "nv")?.first()? == "1",
            })
        })(),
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
    /// the callout's draws fed (records without the At line's co group: all of them; with it, func_00565110's
    /// after the chance came up): ticks
    pub callouts: usize,
    /// lane S34: the callout's block computed (ticks with the co group past the gate), ran, agreeing with
    /// m_770 after; its chances drawn and answered as func_00565110 ran; draws fed after it (func_00565110's)
    pub callout_blocks: usize,
    pub callout_ran: usize,
    pub callout_blocks_same: usize,
    pub callout_chances: usize,
    pub callout_chances_same: usize,
    pub callout_fed: usize,
    pub callout_first_diff: Option<String>,
    /// lane S34: func_00565D30's case computed (Aw lines with their inputs): agreeing with the line (times,
    /// mode, draws), by choice
    pub d30_cases: usize,
    pub d30_same: usize,
    /// of which ChooseWeapon's (the Aw line before the aim's G line)
    pub d30_choose: usize,
    pub d30_first_diff: Option<String>,
    pub d30_by: std::collections::BTreeMap<String, usize>,
    /// func_00565D30's 0.5 chance: drawn, its answer the record's fire mode
    pub burst_chances: usize,
    pub burst_same: usize,
    pub burst_first_diff: Option<String>,
    /// the regions of kind 6 met (a SEAL in one at a push)
    pub in_region6: usize,
    /// lane S36: firing ticks the stack's flags decided (a HOLD on top or a GOTO on the stack, read from the `st`
    /// group: func_00607830 and func_005658D0)
    pub stack_flags_read: usize,
    /// lane S36: pushes covering a prone SEAL's HOLD (its signal's draw ours)
    pub hold_signals: usize,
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
    /// lane S36: sprays the empty item stopped (the `am` group: the tick went on)
    pub spray_empty: usize,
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
    /// lane S34: every tick computed, in the record's order (the mission lane's API: [`frame_draws`])
    pub tick_draws: Vec<TickDraws>,
}

/// Lane S34: one AttackTick's draws -- the frame, the SEAL, its path, where in the record's stream its first
/// draw falls (the count of `[rand]` draws before it), the steps it took (`Step::Roll` of the trigger words,
/// `Step::Chance` with its answer, `Step::Fed(n)` draws not modelled) and the draws ours and fed.
#[derive(Clone, Debug, PartialEq)]
pub struct TickDraws {
    pub frame: usize,
    pub id: u32,
    pub path: Path,
    pub start: u64,
    pub steps: Vec<Step>,
    pub ours: u32,
    pub fed: u32,
}

/// Lane S34: one frame's AttackTick draws (the mission lane's census of the AI's share): the frame's total
/// and its ticks in the order they ran.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameDraws {
    pub frame: usize,
    pub count: Count,
    pub ticks: Vec<TickDraws>,
}

/// Lane S34: the API the mission lane calls -- [`check_gate`] on a record carrying the AI's trace
/// (`PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1`: the `[ai] <id> At/Ar/Aw/Ag` lines, the `p`, `L`, `Q` and `G` lines the
/// gate reads), its ticks grouped by frame: per frame the AI's AttackTick draws computed (`count.ours`) and
/// those still fed (`count.fed`: the magazine's test, func_00565110's own draws, a tick the gate refused), each
/// tick's place in the stream and its steps. `gate` None computes the paths and rolls only (the firing path's
/// gate fed from the record, as [`check`]). Frames with no AttackTick draw are left out.
pub fn frame_draws(log: &str, gate: Option<&GateCtx>) -> Vec<FrameDraws> {
    frame_draws_from(log, gate, None)
}

/// Lane S38 (the mission lane's request): [`frame_draws`] with the stream starting from a given 64-bit LCG state
/// (`state`: the word [`Lcg`] holds -- the state BEFORE the log's first `[rand]` draw), for a log made without the
/// `[rand] seed` line or cut from the middle of a run. `None` is [`frame_draws`] (state 0 until a `seed` line). A
/// `[rand] seed <n>` or `[rand] state <hex>` line in the log re-seeds where it comes.
pub fn frame_draws_from(log: &str, gate: Option<&GateCtx>, state: Option<u64>) -> Vec<FrameDraws> {
    let r = check_gate_from(log, Neg::default(), gate, state);
    let mut out: Vec<FrameDraws> = Vec::new();
    for t in r.tick_draws {
        if t.ours + t.fed == 0 {
            continue;
        }
        if out.last().map(|f| f.frame) != Some(t.frame) {
            out.push(FrameDraws { frame: t.frame, ..Default::default() });
        }
        let f = out.last_mut().unwrap();
        f.count.ours += u64::from(t.ours);
        f.count.fed += u64::from(t.fed);
        f.ticks.push(t);
    }
    out
}

/// Lane S38: a `[rand] state` line's word -- hex, with or without `0x`.
pub fn parse_state(w: Option<&str>) -> Option<u64> {
    let w = w?;
    u64::from_str_radix(w.strip_prefix("0x").unwrap_or(w), 16).ok()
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
    q: Vec<(i32, Option<(i32, f32, i32)>, u64, bool)>,
    g4: Vec<([u32; 3], u32, u64, usize)>,
    /// lane S34: func_00565110's `Ag` lines since PreTick began (item, flags, answer, draws inside)
    ag: Vec<(i32, u32, bool, u32)>,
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
    check_gate_from(log, neg, gate, None)
}

/// Lane S38: [`check_gate`] from a given LCG state (see [`frame_draws_from`]).
pub fn check_gate_from(log: &str, neg: Neg, gate: Option<&GateCtx>, state: Option<u64>) -> Report {
    let mut r = Report::default();
    let mut ctx: std::collections::BTreeMap<u32, SealCtx> = Default::default();
    // lane S32: the draws since the last first placement (the LCG before each; the last four kept) and the
    // constructor's words computed per SEAL
    let mut win: std::collections::VecDeque<Lcg> = Default::default();
    let mut made: std::collections::BTreeMap<u32, Trigger> = Default::default();
    let mut g = Lcg(state.unwrap_or(0));
    // the draws since the last At line: (value, the LCG state before it)
    let mut pending: Vec<(i32, Lcg)> = Vec::new();
    let mut subs: Vec<(SubLine, usize)> = Vec::new();
    let mut words: std::collections::BTreeMap<u32, Trigger> = Default::default();
    let mut frame = 0usize;
    let mut cur = Count::default();
    for (ln, line) in log.lines().enumerate() {
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse::<u32>().ok()) {
                    g = Lcg::srand(s);
                }
                continue;
            }
            // lane S38: `[rand] state <hex>` -- the LCG's whole 64-bit state (before the next draw), as a mission side
            // writes it when it hands over a stream it did not seed here
            if t.first() == Some(&"state") {
                if let Some(s) = parse_state(t.get(1).copied()) {
                    g = Lcg(s);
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
                c.ag.clear();
            }
            "L" => {
                if let Some(st) = l_stack(&t) {
                    ctx.entry(id).or_default().stack = Some(st);
                }
            }
            "Q" => {
                let Some(k) = t.get(2).and_then(|x| x.parse::<i32>().ok()) else { continue };
                let sc = after_kw(&t, "sc").and_then(|v| Some((v.get(1)?.parse().ok()?, hexf(v.get(2)?)?, v.get(3)?.parse().ok()?)));
                let ans = after_kw(&t, "r").and_then(|v| v.first()).is_some_and(|x| *x == "1");
                ctx.entry(id).or_default().q.push((k, sc, r.draws, ans));
            }
            "G" if t.get(2) == Some(&"4") => {
                let dir = (|| Some([hexf(t.get(4)?)?.to_bits(), hexf(t.get(5)?)?.to_bits(), hexf(t.get(6)?)?.to_bits()]))();
                let dot = after_kw(&t, "dot").and_then(|v| hexf(v.first()?));
                if let (Some(dir), Some(dot)) = (dir, dot) {
                    ctx.entry(id).or_default().g4.push((dir, dot.to_bits(), r.draws, ln));
                }
            }
            "Ag" => {
                // `Ag <item> <flags> -> <answer> nd <n>`
                let a = (|| Some((t.get(2)?.parse().ok()?, u32::from_str_radix(t.get(3)?, 16).ok()?, *t.get(5)? == "1", after_kw(&t, "nd")?.first()?.parse().ok()?)))();
                if let Some(a) = a {
                    ctx.entry(id).or_default().ag.push(a);
                }
            }
            "Ar" | "Aw" => {
                if let Some(s) = parse_sub(id, *kind == "Aw", &t[2..]) {
                    subs.push((s, ln));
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
                if neg.gate.ammo_ignored {
                    i.ammo = None;
                }
                // lane S36: a spray stopped by its empty item (the tick goes on past func_005659E0)
                if !i.navy && i.spray > 0.0 && i.ammo == Some(false) {
                    r.spray_empty += 1;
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
                // lane S34: func_00565D30's Aw lines told apart by the aim's G line: ChooseWeapon's before it (or
                // in a tick with none), the timer's after it
                let g4_ln = ctx.get(&id).and_then(|c| c.g4.last().map(|g| g.3));
                let choose_line = mine.iter().find(|s| s.0.d30 && g4_ln.is_none_or(|g| s.1 < g));
                let d30 = mine.iter().find(|s| s.0.d30 && g4_ln.is_some_and(|g| s.1 > g));
                let fed_d30 = |s: &SubLine| {
                    let set = s.after.t734 != s.before.t734 || s.after.t73c != s.before.t73c || s.after.m744.to_bits() != s.before.m744.to_bits();
                    let times = set.then_some([s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]]);
                    let own = times.map_or(0, |_| roll_draws(s.after.t734) + roll_draws(s.after.t73c));
                    (s.nd.saturating_sub(own), times)
                };
                let choose_fed = choose_line.map(|(s, _)| fed_d30(s));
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
                let _ = &fed_d30;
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
                    let ff = FireFed { reached, pre: 0, empty_mag, d30: d30f, choose: choose_fed };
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
                            r.tick_draws.push(TickDraws { frame, id, path: p, start: r.draws - u64::from(at.nd), steps: vec![Step::Fed(at.nd)], ours: 0, fed: at.nd });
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
                // lane S34: whether func_00565110 ran in the tick (an Ag line of item 255: the callout's chance came
                // up) and the tick's Aw line
                let mut callout_ag: Option<bool> = None;
                let mut d30_line: Option<SubLine> = None;
                if let (Some(gc), Some(f), Path::Fire) = (gate, ff.as_ref(), p) {
                    let c = ctx.entry(id).or_default();
                    let s0 = r.draws - u64::from(at.nd);
                    if f.empty_mag {
                        r.gate.empty_mag += 1;
                    } else {
                        r.gate.ticks += 1;
                        let res = (|| -> Result<(FirePlan, Gate, Option<i32>, Option<i32>, Option<Option<Option<f32>>>), String> {
                            let pl = c.p.as_ref().ok_or("no p line")?;
                            let stack = c.stack.clone().unwrap_or_default();
                            // the push's Q line: the last of TARGET or PURSUE since PreTick began
                            let q = c.q.iter().rev().find(|q| q.0 == 26 || q.0 == 12).copied();
                            let reg6 = gc.region6(pl.here);
                            let gi = GateIn { p: pl, stack: &stack, script: q.and_then(|q| q.1), region6: reg6 };
                            let gt = self::gate(&gc.k, &i, &gi, neg.gate).map_err(|e| e.to_string())?;
                            if i.st.is_some_and(|h| h.top.0 == 2) || (i.st.is_some() && stack.contains(&8)) {
                                r.gate.stack_flags_read += 1;
                            }
                            if reg6 && gt.push != Push::None {
                                r.gate.in_region6 += 1;
                            }
                            let vec = i.tg.vec.map(f32::to_bits);
                            let g4 = c.g4.iter().rev().find(|g| g.0 == vec).copied();
                            // draws before the dot (the record's): the push's chance and the callout's
                            let pre = g4.map(|g| g.2.saturating_sub(s0));
                            // lane S36: the push covering a HOLD (CanPushAiState's answer: the record's Q) signals it
                            // (CAiSHold::OnSignal(2): ChangeStanceDelayed(prone, crouched, -1) -- one rand for its delay
                            // while the SEAL is or is asked prone); teammate 4 at s36-holdC frame 4663 (held prone,
                            // PURSUE pushed over the hold)
                            let hold_signal = gt.push != Push::None
                                && q.is_some_and(|q| q.3)
                                && !neg.gate.hold_ignored
                                && i.st.is_some_and(|h| h.top.0 == 2)
                                && (pl.stance == 2 || pl.stance_asked == 2);
                            if hold_signal {
                                r.gate.hold_signals += 1;
                            }
                            let push_draws = u64::from(gt.push == Push::Chance) + u64::from(hold_signal);
                            // lane S34: the callout's block and chance (with the At line's co group), past the gate
                            // and the no-shoot test: where the gate fires
                            let ck = if neg.gate.callout_wait_ignored { GateConsts { grenade_wait: f32::NEG_INFINITY, ..gc.k } } else { gc.k };
                            let blk = if gt.fire { at.co.map(|co| callout(&ck, &i, &co)) } else { None };
                            let co_chance = blk.flatten().flatten();
                            let co_draws = u64::from(co_chance.is_some());
                            let tc = if neg.gate.target_half { 0.5 } else { gc.k.target_chance };
                            let plan_of = |s: &SubLine| {
                                // lane S34: the case computed from the Aw line's inputs
                                if let Some(cs) = s.case {
                                    return match d30_case(&cs, neg.gate.d30) {
                                        D30Choice::None => D30Plan { chance: None, fed: s.nd, times: None },
                                        D30Choice::Fixed(t, _) => D30Plan { chance: None, fed: 0, times: Some(t) },
                                        D30Choice::Chance(t) => D30Plan { chance: Some(gc.k.burst_chance), fed: 0, times: Some(t) },
                                    };
                                }
                                let near = [s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]] == [0.5, 1.0, 0.5, 0.5];
                                let set = s.after.t734 != s.before.t734 || s.after.t73c != s.before.t73c || s.after.m744.to_bits() != s.before.m744.to_bits();
                                let times = set.then_some([s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]]);
                                // the chance: no Navy SEAL, the target within reach (the near case's times), the
                                // weapon's most not BURST (fed: the kit untraced -- M51's enemies' rifles)
                                let ch = (near && !i.navy).then_some(gc.k.burst_chance);
                                let own = u32::from(ch.is_some()) + times.map_or(0, |t| roll_draws([t[0], t[1]]) + roll_draws([t[2], t[3]]));
                                D30Plan { chance: ch, fed: s.nd.saturating_sub(own), times }
                            };
                            let d30 = d30.map(|(s, _)| plan_of(s));
                            // lane S34: ChooseWeapon's func_00565D30, before the push (its draws among those before the dot)
                            let choose = choose_line.map(|(s, _)| plan_of(s));
                            let choose_draws = u64::from(choose.map_or(0, |d| u32::from(d.chance.is_some()) + d.fed + d.times.map_or(0, |t| roll_draws([t[0], t[1]]) + roll_draws([t[2], t[3]]))));
                            let callout = match pre {
                                Some(n) if n >= choose_draws + push_draws + co_draws => (n - choose_draws - push_draws - co_draws) as u32,
                                Some(n) => return Err(format!("{n} draws before the dot, ChooseWeapon's {choose_draws}, the push's chance {push_draws}, the callout's {co_draws}")),
                                None => 0,
                            };
                            let plan = FirePlan {
                                hold_signal,
                                target_chance: (gt.push == Push::Chance).then_some(tc),
                                callout_chance: co_chance,
                                callout,
                                empty_mag: false,
                                reached: gt.reached,
                                d30: if gt.reached { d30 } else { None },
                                choose,
                            };
                            let qk = q.map(|q| q.0);
                            Ok((plan, gt, qk, g4.map(|g| g.1 as i32), blk))
                        })();
                        match res {
                            Ok((pl, gt, qk, gdot, blk)) => {
                                // lane S34: the callout's block against m_770 after the tick (the clock when it ran),
                                // its fed draws against func_00565110's Ag lines (when the chance came up)
                                if let (Some(co), Some(after)) = (at.co, at.co_after) {
                                    let ran = blk.flatten().is_some();
                                    r.gate.callout_blocks += 1;
                                    r.gate.callout_ran += usize::from(ran);
                                    let want = if ran { i.clock } else { co.m770 };
                                    if after.to_bits() == want.to_bits() {
                                        r.gate.callout_blocks_same += 1;
                                    } else if r.gate.callout_first_diff.is_none() {
                                        r.gate.callout_first_diff = Some(format!("frame {frame} seal {id}: the block ran ours {ran} (m_5c8 {} m_770 {} clock {}), m_770 after {after}", co.m5c8, co.m770, i.clock));
                                    }
                                    let ag: Vec<(i32, u32, bool, u32)> = c.ag.iter().copied().filter(|a| a.0 == 255).collect();
                                    let ag_nd: u32 = ag.iter().map(|a| a.3).sum();
                                    if pl.callout != ag_nd && r.gate.callout_first_diff.is_none() {
                                        r.gate.callout_first_diff = Some(format!("frame {frame} seal {id}: {} draws after the callout's chance, func_00565110's {ag_nd}", pl.callout));
                                    }
                                    r.gate.callout_fed += pl.callout as usize;
                                    callout_ag = Some(!ag.is_empty());
                                }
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
                                d30_line = d30.map(|s| s.0);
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
                                Step::Chance(_) | Step::Draw => {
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
                            let choose_hit = plan.as_ref().and_then(|p| p.choose).and_then(|d| d.chance).and_then(|_| chances.next());
                            let push_hit = (gt.push == Push::Chance).then(|| chances.next()).flatten();
                            let co_hit = plan.as_ref().and_then(|p| p.callout_chance).and_then(|_| chances.next());
                            let burst_hit = chances.next();
                            if let Some(h) = co_hit {
                                r.gate.callout_chances += 1;
                                if Some(h) == callout_ag {
                                    r.gate.callout_chances_same += 1;
                                } else if r.gate.callout_first_diff.is_none() {
                                    r.gate.callout_first_diff = Some(format!("frame {frame} seal {id}: the callout's chance came up {h}, func_00565110 ran {callout_ag:?}"));
                                }
                            } else if callout_ag == Some(true) && r.gate.callout_first_diff.is_none() {
                                r.gate.callout_first_diff = Some(format!("frame {frame} seal {id}: func_00565110 ran with no chance of ours"));
                            }
                            if let Some(h) = choose_hit {
                                r.gate.burst_chances += 1;
                                let h = h != neg.gate.burst_inverted;
                                let fm = choose_line.and_then(|s| s.0.fm);
                                if Some(if h { 2 } else { 3 }) == fm {
                                    r.gate.burst_same += 1;
                                } else if r.gate.burst_first_diff.is_none() {
                                    r.gate.burst_first_diff = Some(format!("frame {frame} seal {id}: ChooseWeapon's 0.5 chance came up {h}, the fire mode {fm:?}"));
                                }
                            }
                            // lane S34: func_00565D30's case against its Aw lines (ChooseWeapon's, the timer's) -- the mode
                            // it set, the times, its draws
                            for s in choose_line.map(|s| s.0).into_iter().chain(d30_line.filter(|_| gt.reached)) {
                                if let Some(cs) = s.case {
                                    r.gate.d30_cases += 1;
                                    let ch = d30_case(&cs, neg.gate.d30);
                                    *r.gate.d30_by.entry(format!("{ch:?}")).or_default() += 1;
                                    let words = [s.after.t734[0], s.after.t734[1], s.after.t73c[0], s.after.t73c[1]].map(f32::to_bits);
                                    let ok = match ch {
                                        D30Choice::None => s.nd == 0 && s.after.t734 == s.before.t734 && s.after.t73c == s.before.t73c && s.fm == Some(cs.mode0),
                                        D30Choice::Fixed(t, m) => t.map(f32::to_bits) == words && s.fm == Some(m) && s.nd == roll_draws([t[0], t[1]]) + roll_draws([t[2], t[3]]),
                                        D30Choice::Chance(t) => t.map(f32::to_bits) == words && s.nd == 1 + roll_draws([t[0], t[1]]) + roll_draws([t[2], t[3]]),
                                    };
                                    if ok {
                                        r.gate.d30_same += 1;
                                        r.gate.d30_choose += usize::from(choose_line.is_some_and(|c| c.0 == s));
                                    } else if r.gate.d30_first_diff.is_none() {
                                        r.gate.d30_first_diff = Some(format!("frame {frame} seal {id}: ours {ch:?}, the Aw line's {s:?}"));
                                    }
                                }
                            }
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
                            r.tick_draws.push(TickDraws { frame, id, path: p, start: r.draws - u64::from(at.nd), steps: vec![Step::Fed(at.nd)], ours: 0, fed: at.nd });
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
                        r.tick_draws.push(TickDraws { frame, id, path: p, start: r.draws - u64::from(at.nd), steps: steps.clone(), ours, fed });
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
                        r.tick_draws.push(TickDraws { frame, id, path: p, start: r.draws - u64::from(at.nd), steps: vec![Step::Fed(at.nd)], ours: 0, fed: at.nd });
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

/// Lane S34: SensorPreTick's own draws beside AttackTick's (seal_sensors.cpp) -- its tunings (OVL2, r0001): the
/// grenade wait (`data_0064FF80`, as AttackTick's), SensorPreTick's callout factor (`data_006509F8`, times
/// `m_aiParams.training`) and the react test's chance (the literal 0.25).
#[derive(Clone, Copy, Debug)]
pub struct SensorConsts {
    pub grenade_wait: f32,
    pub callout_chance: f32,
    pub react_chance: f32,
}

impl SensorConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<SensorConsts> {
        let one = |va: u32| zsealetc.at(va, 4).and_then(|b| Some(f32::from_le_bytes(b.try_into().ok()?)));
        Some(SensorConsts { grenade_wait: one(0x0064_FF80)?, callout_chance: one(0x0065_09F8)?, react_chance: 0.25 })
    }
}

/// `react` as SensorPreTick and OnSetTargetVisible compute it from the AI's own target: true without a valid
/// one; with one, false while it is held (bit 9 of `m_6a8`, the target's flags), else whether it has been unseen
/// for more than 3 s (GetTimeSinceLastSighting: the clock less `m_time_lost_sight`).
pub fn react_own(tg: &Tg, clock: f32) -> bool {
    if !tg.valid {
        return true;
    }
    let held = tg.flags & 0x200 != 0;
    !held && crate::target::time_since_last_sighting(clock, tg.time_lost_sight) > 3.0
}

/// SensorPreTick's callout after AttackTick (seal_sensors.cpp): not reacting (the own target held, or seen
/// within 3 s), not a Navy SEAL, the clock past `m_770` by more than the wait -- then `data_0066B7C8 ||
/// SensorChance(data_006509F8 * training)` (one draw unless forced; func_00565110 when it holds) and `m_770` the
/// clock. Read on the target and `m_770` as AttackTick left them (the At line's `tga` and `co` after).
/// `Some(Some(chance))` a draw, `Some(None)` forced, `None` the block not run.
pub fn sensor_callout(k: &SensorConsts, navy: bool, clock: f32, m770: f32, training: f32, forced: bool, tga: &Tg) -> Option<Option<f32>> {
    let react = react_own(tga, clock);
    let runs = !react && !navy && !(clock - m770 <= k.grenade_wait);
    runs.then(|| (!forced).then_some(k.callout_chance * training))
}

/// OnSetTargetVisible's inputs at entry (the `W 1` line, lane S34): the target seen or lost, its flags (bit 9
/// seen before, bit 8 heard), its `m_distSq`, GetAiAware, IsNavySeal, the clock and the AI's own target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReactIn {
    pub ent: u32,
    pub visible: bool,
    pub flags: u32,
    pub dist_sq: f32,
    pub aware: i32,
    pub navy: bool,
    pub clock: f32,
    pub tg: Tg,
}

/// The react test's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum React {
    /// not reached (lost, seen before, a Navy SEAL's callout, heard, the own target held or seen within 3 s)
    None,
    /// func_00605770 at once (unaware below GENERAL and within 250: no draw)
    Callout,
    /// `SensorChance(0.25)`: func_00605770 when it comes up (one draw) -- the refusal when it does not
    Chance,
}

/// The react test's negative controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReactNeg {
    /// the own target not read (every fresh sighting reacts)
    pub own_ignored: bool,
    /// the at-once arm not read (every reaction by the chance)
    pub near_ignored: bool,
    /// SensorPreTick's callout with its react not read (the block whenever the wait has passed)
    pub callout_react_ignored: bool,
}

/// CSealCtrlAi::OnSetTargetVisible's react test (seal_sensors.cpp, OVL2 0x5CA470): seen, not seen before (bit
/// 9), not a Navy SEAL, not heard (bit 8), reacting ([`react_own`]) -- then func_00605770 at once when the AI's
/// alertness is below GENERAL (2) and the target within 250 (`m_distSq < 62500`), else by `SensorChance(0.25)`.
pub fn react(i: &ReactIn, neg: ReactNeg) -> React {
    if !i.visible || i.flags & 0x200 != 0 || i.navy || i.flags & 0x100 != 0 {
        return React::None;
    }
    if !neg.own_ignored && !react_own(&i.tg, i.clock) {
        return React::None;
    }
    if !neg.near_ignored && i.aware < 2 && i.dist_sq < 62500.0 {
        React::Callout
    } else {
        React::Chance
    }
}

/// Lane S34: SensorPreTick's draws held to a record ([`check_sensors`]).
#[derive(Clone, Debug, Default)]
pub struct SensorReport {
    /// W 1 lines with their inputs (a traced AI's OnSetTargetVisible), by outcome
    pub react_lines: usize,
    pub react_by: std::collections::BTreeMap<String, usize>,
    /// fresh sightings the AI's own target kept from reacting (held, or seen within 3 s) -- where the
    /// own-target control can part
    pub react_own_blocked: usize,
    /// the outcome agreeing with the record: func_00605770's `R 1 70 1.0` line inside the W..Wx window as ours
    /// (a callout at once, or the chance come up), none where ours has none
    pub react_same: usize,
    pub react_first_diff: Option<String>,
    /// the 0.25 chances drawn (ours: the window's first draw), came up, and refused (the AI not reacting)
    pub react_chances: usize,
    pub react_hits: usize,
    pub react_refusals: usize,
    /// the refusals by the sighted entity's id (a teammate's, the player's)
    pub refusals_by_ent: std::collections::BTreeMap<u32, usize>,
    /// the windows' draws ours (the chance) and fed (func_00605770's own, EnemyCallout's ...)
    pub react_count: Count,
    /// SensorPreTick's callout: At lines with `co` and `tga` (lane S34), blocks ran, the chances drawn (the draw
    /// right after the At line), answered as func_00565110 ran (an `Ag` of item 255 before the SEAL's next `p`),
    /// and `m_770` at the SEAL's next At as ours
    pub callout_ticks: usize,
    pub callout_ran: usize,
    pub callout_chances: usize,
    pub callout_same: usize,
    pub callout_m770_same: usize,
    pub callout_m770_checks: usize,
    pub callout_first_diff: Option<String>,
    pub callout_count: Count,
}

/// Lane S34: held to a record with the lane's lines -- OnSetTargetVisible's react test on every `W 1` line (its
/// 0.25 chance drawn on the window's first draw and answered as func_00605770 ran) and SensorPreTick's callout
/// after every `At` line. The stream stepped from its seed as [`check_gate`]'s.
pub fn check_sensors(log: &str, k: &SensorConsts, neg: ReactNeg) -> SensorReport {
    let mut r = SensorReport::default();
    let mut g = Lcg(0);
    let mut frame = 0usize;
    // a W window open per SEAL: (its outcome, the inputs, the chance's answer once drawn, R seen)
    struct Win {
        out: React,
        ent: u32,
        hit: Option<bool>,
        called: bool,
        r_nd: u32,
    }
    let mut wins: std::collections::BTreeMap<u32, Win> = Default::default();
    // the next draw awaited: a W window's chance or SensorPreTick's callout (by SEAL, in order)
    let mut awaiting: std::collections::VecDeque<(u32, bool, f32)> = Default::default();
    // per SEAL: SensorPreTick's callout chance answer awaiting its Ag (Some(hit)), Ag seen; m_770 expected
    let mut sc_wait: std::collections::BTreeMap<u32, (bool, bool)> = Default::default();
    let mut m770_next: std::collections::BTreeMap<u32, f32> = Default::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.first() == Some(&"seed") {
                if let Some(s) = t.get(1).and_then(|x| x.parse::<u32>().ok()) {
                    g = Lcg::srand(s);
                }
                continue;
            }
            // lane S38: `[rand] state <hex>` -- the LCG's whole 64-bit state (before the next draw), as a mission side
            // writes it when it hands over a stream it did not seed here
            if t.first() == Some(&"state") {
                if let Some(s) = parse_state(t.get(1).copied()) {
                    g = Lcg(s);
                }
                continue;
            }
            if t.last().and_then(|x| x.parse::<i32>().ok()).is_none() {
                continue;
            }
            let mut before = g;
            g.rand();
            if let Some((id, is_w, c)) = awaiting.pop_front() {
                let h = chance(c, &mut before);
                if is_w {
                    if let Some(w) = wins.get_mut(&id) {
                        w.hit = Some(h);
                    }
                } else {
                    sc_wait.insert(id, (h, false));
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else { continue };
        match *kind {
            "W" if t.get(2) == Some(&"1") => {
                let inp = (|| {
                    Some(ReactIn {
                        ent: t.get(3)?.parse().ok()?,
                        visible: *t.get(4)? == "1",
                        flags: u32::from_str_radix(after_kw(&t, "fl")?.first()?, 16).ok()?,
                        dist_sq: hexf(after_kw(&t, "ds")?.first()?)?,
                        aware: after_kw(&t, "aw")?.first()?.parse().ok()?,
                        navy: *after_kw(&t, "nv")?.first()? == "1",
                        clock: hexf(after_kw(&t, "ck")?.first()?)?,
                        tg: Tg::parse(after_kw(&t, "tg")?)?,
                    })
                })();
                let Some(inp) = inp else { continue };
                let out = react(&inp, neg);
                r.react_lines += 1;
                if out == React::None && react(&inp, ReactNeg { own_ignored: true, ..neg }) != React::None {
                    r.react_own_blocked += 1;
                }
                *r.react_by.entry(format!("{out:?}")).or_default() += 1;
                if out == React::Chance {
                    awaiting.push_back((id, true, k.react_chance));
                }
                wins.insert(id, Win { out, ent: inp.ent, hit: None, called: false, r_nd: 0 });
            }
            "R" => {
                if let Some(w) = wins.get_mut(&id) {
                    // func_00605770(ai, true, 70, 1.0): the react test's
                    if t.get(2) == Some(&"1") && t.get(3) == Some(&"70") && t.get(4).and_then(|x| hexf(x)) == Some(1.0) {
                        w.called = true;
                        w.r_nd += after_kw(&t, "nd").and_then(|v| v.first()?.parse().ok()).unwrap_or(0);
                    }
                }
            }
            "Wx" => {
                let Some(w) = wins.remove(&id) else { continue };
                let nd: u32 = t.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
                let ours = u32::from(w.out == React::Chance);
                // a W window whose chance never drew (no draw in it): the awaited draw dropped
                if w.out == React::Chance && w.hit.is_none() {
                    awaiting.retain(|a| !(a.0 == id && a.1));
                }
                let want = match w.out {
                    React::None => false,
                    React::Callout => true,
                    React::Chance => w.hit == Some(true),
                };
                if w.out == React::Chance {
                    r.react_chances += 1;
                    if w.hit == Some(true) {
                        r.react_hits += 1;
                    } else {
                        r.react_refusals += 1;
                        *r.refusals_by_ent.entry(w.ent).or_default() += 1;
                    }
                }
                if want == w.called && nd >= ours {
                    r.react_same += 1;
                } else if r.react_first_diff.is_none() {
                    r.react_first_diff = Some(format!("frame {frame} seal {id}: ours {:?} (chance {:?}), func_00605770 ran {}, the window's draws {nd}", w.out, w.hit, w.called));
                }
                r.react_count.ours += u64::from(ours.min(nd));
                r.react_count.fed += u64::from(nd.saturating_sub(ours));
            }
            "p" => {
                if let Some((h, seen)) = sc_wait.remove(&id) {
                    if h == seen {
                        r.callout_same += 1;
                    } else if r.callout_first_diff.is_none() {
                        r.callout_first_diff = Some(format!("frame {frame} seal {id}: SensorPreTick's callout chance came up {h}, func_00565110 ran {seen}"));
                    }
                }
            }
            "Ag" => {
                if let Some(w) = sc_wait.get_mut(&id)
                    && t.get(2) == Some(&"255")
                {
                    w.1 = true;
                    r.callout_count.fed += after_kw(&t, "nd").and_then(|v| v.first()?.parse::<u64>().ok()).unwrap_or(0);
                }
            }
            "At" => {
                let Some(at) = parse_at(id, &t[2..]) else { continue };
                let (Some(co), Some(after), Some(tga)) = (at.co, at.co_after, after_kw(&t, "tga").and_then(|v| Tg::parse(v.get(1..)?))) else { continue };
                // m_770 as the last SensorPreTick left it
                if let Some(m) = m770_next.remove(&id) {
                    r.callout_m770_checks += 1;
                    if m.to_bits() == co.m770.to_bits() {
                        r.callout_m770_same += 1;
                    } else if r.callout_first_diff.is_none() {
                        r.callout_first_diff = Some(format!("frame {frame} seal {id}: m_770 ours {m}, the At line's {}", co.m770));
                    }
                }
                let forced7c8 = after_kw(&t, "co").and_then(|v| v.get(4)).is_some_and(|x| *x != "0");
                r.callout_ticks += 1;
                let tga = if neg.callout_react_ignored { Tg { valid: true, flags: tga.flags | 0x200, ..tga } } else { tga };
                let blk = sensor_callout(k, at.i.navy, at.i.clock, after, co.training, forced7c8, &tga);
                let m = match blk {
                    Some(c) => {
                        r.callout_ran += 1;
                        if let Some(c) = c {
                            r.callout_chances += 1;
                            r.callout_count.ours += 1;
                            awaiting.push_back((id, false, c));
                        }
                        at.i.clock
                    }
                    None => after,
                };
                m770_next.insert(id, m);
            }
            _ => {}
        }
    }
    r
}
