//! Lane sense5: hearing -- the AI events (ai/ai_events.cpp: CAiEvent's in-use and persistent lists, `Create`,
//! the scheduler's `CAiEvent::Tick`, `GetNextEvent`), each SEAL's own event kept up to the frame (seal.cpp's
//! func_00550A80: its footsteps, kind 3, or its corpse, kind 5), `CSealCtrlAi::UpdateEventMask` and
//! `CSealCtrlAi::EventTick`'s two walks (ai/seal_aievent.cpp) -- as far as their answer is decided without
//! `CSealCtrlAi::HandleEvent` (OVL2 0x5F95D0: the event queue, the state's Virtual34, the kinds' reactions --
//! not written). A walk that FINDS an event hands it to HandleEvent: refused there ([`Heard::Found`]). A walk that
//! finds none is the game's: nothing handled, nothing marked (the seen bits only HandleEvent's MarkEvent sets).
//!
//! The footstep's range is decided only between its bounds here: alive and not an asleep AI's, it is
//! `data_0064FCA0` standing (no throttle), else saturated to [`data_0064FCA0`, `data_0064FCA8`] after the speed,
//! the ground's noise, `m_invisible` and theMission+0x170 -- so `max(lo, hi)` bounds it whatever those are; an
//! asleep or dozing AI's is 1e-6 squared; a corpse's 400 (kind 5, seen 10 up) until a HandleEvent clears its kind.
//! [`Event::bound`] says which: a walk that meets an event whose bound reaches the AI is refused as found, since
//! only the exact range would say (`Heard::Maybe`). Not modelled (the callers refuse): a round's pass-by events
//! (seal_control.cpp / seal_ai.cpp: DistToVector within 70 -> AIE_HELPME at 1500), CreateAiEvent's callouts, the
//! ZAnim EVENT task, the explosion's (zwep_projectile.cpp's kind 8).

/// CAiEvent::EVENT
pub const AIE_UNKNOWN: u8 = 0;
pub const AIE_GENERIC: u8 = 1;
pub const AIE_POINT: u8 = 2;
pub const AIE_ENTITY: u8 = 3;
pub const AIE_VOICE: u8 = 4;
pub const AIE_CORPSE: u8 = 5;
pub const AIE_WEPHIT: u8 = 6;
pub const AIE_WEPFIRE: u8 = 7;
pub const AIE_EXPLOSION: u8 = 8;
pub const AIE_HELPME: u8 = 9;
pub const AIE_ALARM: u8 = 10;
pub const AIE_LIGHTSOFF: u8 = 11;
pub const AIE_DOOR: u8 = 12;

/// CAiEvent::NoExpire
pub const NO_EXPIRE: f32 = -99.0;
/// s_eventMinDuration
pub const MIN_DURATION: f32 = 0.1;

const fn bits(k: &[u8]) -> u32 {
    let mut m = 0u32;
    let mut i = 0;
    while i < k.len() {
        m |= 1 << k[i];
        i += 1;
    }
    m
}

/// UpdateEventMask's statics (MakeMaskEx's lists, AIE_NONE last and not a bit).
pub const MASK_ALL: u32 = !(1 << AIE_UNKNOWN);
pub const MASK_ASLEEP: u32 =
    bits(&[AIE_UNKNOWN, AIE_GENERIC, AIE_POINT, AIE_ENTITY, AIE_VOICE, AIE_CORPSE, AIE_DOOR, AIE_HELPME, AIE_ALARM, AIE_LIGHTSOFF]);
pub const MASK_UNAWARE: u32 =
    bits(&[AIE_UNKNOWN, AIE_GENERIC, AIE_POINT, AIE_ENTITY, AIE_CORPSE, AIE_HELPME, AIE_ALARM, AIE_LIGHTSOFF, AIE_EXPLOSION]);
pub const MASK_DEAF: u32 = bits(&[AIE_UNKNOWN, AIE_GENERIC, AIE_ALARM, AIE_LIGHTSOFF, AIE_CORPSE, AIE_POINT, AIE_DOOR]);

/// `CSealCtrlAi::UpdateEventMask` (OVL2 0x572D70): `awake` AiAwake (bits 8 and 9 clear), `online` theNetwork.m_9.
pub fn event_mask(team: u32, awake: bool, online: bool) -> u32 {
    let mut m = MASK_ALL;
    if team & 2 != 0 {
        m &= !MASK_DEAF;
    } else {
        if !awake || team & 0x400_0000 != 0 {
            m &= !MASK_ASLEEP;
        }
        if team & 0x1000_0000 != 0 || team & 0x2_0000 != 0 {
            m &= !MASK_UNAWARE;
        }
    }
    if online {
        m = 0;
    }
    m
}

/// The footstep's constants (OVL2 data: func_00550A80's data_0064FCA0 / data_0064FCA8).
#[derive(Clone, Copy, Debug)]
pub struct Consts {
    pub foot_lo: f32,
    pub foot_hi: f32,
    /// (lane aibody6) data_0064FCB0 (the speed's scale) and data_0064FCB8 (the soil's weight) -- `None` not read
    pub foot_speed: Option<f32>,
    pub foot_soil: Option<f32>,
    /// (lane aibody8) data_00650380: the voice event's duration (func_0055FEE0's CreateAiEvent)
    pub voice_dur: Option<f32>,
    /// (lane aibody23) data_00650BF8: HandleEvent's visible event's Chance factor on the line's visibility
    pub visible_factor: Option<f32>,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        Some(Consts { foot_lo: w(0x0064_FCA0)?, foot_hi: w(0x0064_FCA8)?, foot_speed: w(0x0064_FCB0), foot_soil: w(0x0064_FCB8), voice_dur: w(0x0065_0380), visible_factor: w(0x0065_0BF8) })
    }

    /// The most a living, not-asleep SEAL's footstep range can be (func_00550A80: lo standing, else saturated).
    pub fn foot_max(&self) -> f32 {
        self.foot_lo.max(self.foot_hi)
    }
}

/// (lane aibody6) A living SEAL's footstep range as func_00550A80 makes it (seal.cpp, PrePostTick's; the player's, or
/// an awake AI's): data_0064FCA0 when its controller's throttles 0 and 1 are both zero; else lo..hi by its speed
/// (`f = |sqrt(velW . velW) * data_0064FCB0|`), times the soil's weight by the ground polygon's material's
/// STEALTH_FACTOR (`soil`: `None` no polygon -- m_last_altitude's), 0.01 when m_invisible, times theMission's
/// ai_params.stealth_noise, saturated to lo..hi. Unsquared.
pub fn foot_range(k: &Consts, thr: [f32; 2], vel_w: [f32; 3], soil: Option<f32>, invisible: bool, stealth_noise: f32) -> Result<f32, String> {
    let mut range = k.foot_lo;
    if !(thr[0].abs() + thr[1].abs() <= 0.0) {
        let (b0, b8) = (k.foot_speed.ok_or("func_00550A80: data_0064FCB0 not read")?, k.foot_soil.ok_or("func_00550A80: data_0064FCB8 not read")?);
        let sp = (vel_w[0] * vel_w[0] + vel_w[1] * vel_w[1] + vel_w[2] * vel_w[2]).sqrt();
        let f = (sp * b0).abs();
        range = k.foot_lo * (1.0 - f) + k.foot_hi * f;
        if let Some(s) = soil {
            range *= (2.0 - b8) + (-2.0 * (1.0 - b8) * s);
        }
        if invisible {
            range = 0.01;
        }
        range *= stealth_noise;
        // _saturate(&range, lo, hi)
        if range < k.foot_lo {
            range = k.foot_lo;
        }
        if range > k.foot_hi {
            range = k.foot_hi;
        }
    }
    Ok(range)
}

/// theMission's `ai_params.stealth_noise` (CMission::AI_PARAMS +0x2C: theMission+0x170, Reset's 1.0, mission.rdr's
/// `ai_params { stealth_noise }` over it) -- func_00550A80's footstep factor.
pub fn stealth_noise(mission: &gamez::rdr::Value) -> f32 {
    let mut x = [1.0f32];
    if let Some(ai) = gamez::rdr::findtag(mission, b"ai_params").and_then(|f| f.value()) {
        gamez::rdr::find_real(ai, b"stealth_noise", &mut x);
    }
    x[0]
}

/// How well an event's squared range is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    Exact(f32),
    /// at most this (squared)
    AtMost(f32),
}

impl Range {
    fn sq(self) -> f32 {
        match self {
            Range::Exact(r) | Range::AtMost(r) => r,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub id: u32,
    pub ty: u8,
    pub duration: f32,
    pub pos: [f32; 3],
    pub range_sq: Range,
    pub owner: u32,
    pub visible: bool,
    /// (lane aibody8) m_userdata (0x1C): a voice's sound kind (PlayAiSound's event, CSoundEventView's m_kind -- its low
    /// byte); None where the maker is not known (a record's Q lines do not print it)
    pub userdata: Option<u32>,
}

impl Event {
    pub fn persistent(&self) -> bool {
        self.duration == NO_EXPIRE
    }
}

/// The SEAL's own event as func_00550A80 leaves it (PrePostTick): `alive`, `ai_asleep` (an AI's controller with
/// bit 8 or 9 set), `corpse_kind` whether a dead SEAL's event still has a kind (no HandleEvent has cleared it).
pub fn own_event(k: &Consts, owner: u32, pos: [f32; 3], alive: bool, ai_asleep: bool, corpse_kind: bool) -> Option<Event> {
    let (ty, range_sq, visible, pos) = if alive {
        if ai_asleep {
            (AIE_ENTITY, Range::Exact(0.000_001_000_000_1), false, pos)
        } else {
            let m = k.foot_max();
            (AIE_ENTITY, Range::AtMost(m * m), false, pos)
        }
    } else if corpse_kind {
        (AIE_CORPSE, Range::Exact(160000.0), true, [pos[0], pos[1] + 10.0, pos[2]])
    } else {
        return None;
    };
    Some(Event { id: 0, ty, duration: NO_EXPIRE, pos, range_sq, owner, visible, userdata: Some(0) })
}

/// (lane pplayer16) Where in a frame an event of a kind is made, as the frame's ids order them (CAiEvent::Create's
/// counter): the fires first (entity_tick), then the voices, then the rounds' impacts and the calls for help
/// (weapon_post_tick 8.0: HandleIntersections, MakeWeaponEventCallbacks) -- what sense's and ab8's `[sn] Q` lists show
/// on every frame making two kinds (sn5-meet6A 4623: voice 151, impact 152; ab8-pv 4326: fire 88, voice 89; held by
/// tests/hear_age_record.rs). None: a kind no record has made beside another (the explosions, doors, alarms...).
pub fn creation_rank(ty: u8) -> Option<u8> {
    match ty {
        AIE_WEPFIRE => Some(0),
        AIE_VOICE => Some(1),
        AIE_WEPHIT | AIE_HELPME => Some(2),
        _ => None,
    }
}

/// CAiEvent's lists: the running ones (made by Create with a duration, aged by the scheduler's Tick) and the
/// persistent ones (here each SEAL's own, set up again each frame by the caller: [`own_event`]).
#[derive(Clone, Debug, Default)]
pub struct Pool {
    pub inuse: Vec<Event>,
    pub persist: Vec<Event>,
    pub next_id: u32,
}

impl Pool {
    /// CAiEvent::Create on an Acquire'd event: the next id; persistent or running at least MIN_DURATION.
    pub fn create(&mut self, mut e: Event) {
        e.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        if e.persistent() {
            self.persist.push(e);
        } else {
            if e.duration < MIN_DURATION {
                e.duration = MIN_DURATION;
            }
            self.inuse.push(e);
        }
    }

    /// (lane pplayer15) The pool as a frame's EventTicks (entity_pre_tick, 1.0) meet it, before the events the last
    /// frame made are created: the last frame's "CAiEventTick" (4.5, ITS dT -- `prev_dt`, None on the first frame) ran
    /// after its EventTicks and before everything it made (entity_tick 4.6: CZKit::Fire's AIE_WEPFIRE, the AIs'
    /// voices; weapon_post_tick 8.0: the impacts and OnWeaponEvent's calls), so those are met at their full duration.
    /// The caller creates them after this, in the last frame's order. Held by `tests/hear_age_record.rs` (sense's
    /// `[sn] Q` lists, every frame equal; the order before -- the impacts aged by this frame's dT -- differs).
    pub fn frame_start(&mut self, prev_dt: Option<f32>) {
        if let Some(dt) = prev_dt {
            self.tick(dt);
        }
    }

    /// The "CAiEventTick" task (4.5): every running event's Tick(dT) (`m_duration -= dT`, done at <= 0), the done
    /// ones removed in order (remove_if).
    pub fn tick(&mut self, dt: f32) {
        self.inuse.retain_mut(|e| {
            if e.duration == NO_EXPIRE {
                return true;
            }
            e.duration -= dt;
            !(e.duration <= 0.0)
        });
    }
}

/// What a walk met.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// no event passed GetNextEvent: nothing handled
    None,
    /// GetNextEvent answered this one (exact range): HandleEvent decides -- not written
    Found { persist: bool, id: u32, ty: u8, owner: u32, dist_sq: f32 },
    /// an event whose range is known only by its bound reaches the AI: whether GetNextEvent answers it is not known
    Maybe { persist: bool, ty: u8, owner: u32, dist_sq: f32 },
}

/// `CAiEvent::GetNextEvent` over one list from its start (no seen bits set: only HandleEvent marks), `mask` the AI's,
/// `owner` its id; the first answered that HandleEvent would not answer false without a side effect (`comrade`, see
/// [`event_walks`]).
fn walk(list: &[Event], persist: bool, pos: [f32; 3], mask: u32, owner: u32, scale: f32, comrade: &dyn Fn(u32) -> bool) -> Heard {
    for e in list {
        if mask & (1u32 << (e.ty as u32 & 31)) == 0 {
            continue;
        }
        if e.owner == owner {
            continue;
        }
        // HandleEvent on a comrade's footstep: not seen (ENTITY never marked), the own event's order, the owner's SEAL
        // (func_00572D30: m_26c is never 4 -- InitAiBrain writes 0..3), GetLocation (unknown: false, ENTITY unmarked),
        // not visible, MarkEvent (ENTITY: nothing), the state's Virtual34 (the base's true: the caller's `comrade`
        // answers false for a state that overrides it), AIE_ENTITY's case `if (!comrade)`: false -- whatever the range
        if e.ty == AIE_ENTITY && comrade(e.owner) {
            continue;
        }
        let d = [e.pos[0] - pos[0], e.pos[1] - pos[1], e.pos[2] - pos[2]];
        let dist_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let r = e.range_sq.sq();
        let hit = r == 0.0 || dist_sq < r * scale;
        if hit {
            return match e.range_sq {
                Range::Exact(_) => Heard::Found { persist, id: e.id, ty: e.ty, owner: e.owner, dist_sq },
                Range::AtMost(_) => Heard::Maybe { persist, ty: e.ty, owner: e.owner, dist_sq },
            };
        }
    }
    Heard::None
}

/// `CSealCtrlAi::EventTick`'s walks for an AI at `pos` (its m_posW), `id` its entity id, `mask` its m_eventMask,
/// `scale` m_audiofactor x func_005750D0(6), `awake` (bits 8, 9 clear: the persistent walk). `comrade(owner)`: the
/// event's owner a SEAL sharing a team bit with the AI AND the AI's top state's Virtual34 the base's (not
/// CAiSAction's or CAiSBreach's) -- HandleEvent then answers a footstep false with no side effect. The alternate-frame
/// return is NOT applied: an event any walk could meet is answered (the frame's parity, zVid.frameNumber ^ the id,
/// only decides which walk meets it first). The own event's look (SetLookPosW(5) while it lasts) is the caller's.
pub fn event_walks(p: &Pool, pos: [f32; 3], id: u32, mask: u32, scale: f32, awake: bool, comrade: &dyn Fn(u32) -> bool) -> Heard {
    if mask != 0 {
        let h = walk(&p.inuse, false, pos, mask, id, scale, comrade);
        if h != Heard::None {
            return h;
        }
    }
    if !awake {
        return Heard::None;
    }
    walk(&p.persist, true, pos, mask, id, scale, comrade)
}

/// What [`event_walks_judged`] hands its judge: the event, whether it is on the persistent list, its distance
/// squared, and whether its range is only bounded (`Range::AtMost`: GetNextEvent might not answer it at all).
pub struct Met<'a> {
    pub ev: &'a Event,
    pub persist: bool,
    pub dist_sq: f32,
    pub bounded: bool,
}

fn walk_judged(
    list: &[Event],
    persist: bool,
    pos: [f32; 3],
    mask: u32,
    owner: u32,
    scale: f32,
    seen: &dyn Fn(&Event) -> bool,
    judge: &mut dyn FnMut(&Met) -> Result<bool, String>,
) -> Result<bool, String> {
    for e in list {
        if mask & (1u32 << (e.ty as u32 & 31)) == 0 || e.owner == owner {
            continue;
        }
        if e.ty != AIE_ENTITY && seen(e) {
            continue;
        }
        let d = [e.pos[0] - pos[0], e.pos[1] - pos[1], e.pos[2] - pos[2]];
        let dist_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let r = e.range_sq.sq();
        if r == 0.0 || dist_sq < r * scale {
            let m = Met { ev: e, persist, dist_sq, bounded: matches!(e.range_sq, Range::AtMost(_)) };
            if judge(&m)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Lane aibody5: `CSealCtrlAi::EventTick`'s two walks (after its own event's Tick and the alternate-frame return,
/// the caller's) with HandleEvent as `judge`: GetNextEvent's answers in order -- the mask, the owner, the AI's seen
/// bit (`seen`: never a footstep's), the range -- each judged until one is taken; the persistent walk only awake and
/// with none taken. Answers whether one was taken.
pub fn event_walks_judged(
    p: &Pool,
    pos: [f32; 3],
    id: u32,
    mask: u32,
    scale: f32,
    awake: bool,
    seen: &dyn Fn(&Event) -> bool,
    judge: &mut dyn FnMut(&Met) -> Result<bool, String>,
) -> Result<bool, String> {
    let mut handled = false;
    if mask != 0 {
        handled = walk_judged(&p.inuse, false, pos, mask, id, scale, seen, judge)?;
    }
    if !awake {
        return Ok(handled);
    }
    if !handled {
        handled = walk_judged(&p.persist, true, pos, mask, id, scale, seen, judge)?;
    }
    Ok(handled)
}

/// The AI's own event (SEAL_AI_PARAMS' CAiEvent at 0x628: CAiEvent's constructor -- duration 0 -- until
/// SetAiEvent): its Tick at EventTick's start and whether it still lasts after (`Expired`'s complement: the look).
pub fn own_tick(duration: &mut f32, dt: f32) -> bool {
    if *duration != NO_EXPIRE {
        *duration -= dt;
    }
    !(*duration != NO_EXPIRE && *duration <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks() {
        // a Navy SEAL hears all but the deaf set; an asleep terrorist only weapon fire, hits and explosions
        assert_eq!(event_mask(2, true, false) & (1 << AIE_ENTITY), 1 << AIE_ENTITY);
        assert_eq!(event_mask(2, true, false) & (1 << AIE_CORPSE), 0);
        assert_eq!(event_mask(4, false, false), (1 << AIE_WEPHIT) | (1 << AIE_WEPFIRE) | (1 << AIE_EXPLOSION) | 0xFFFF_E000);
        assert_eq!(event_mask(4, true, true), 0);
    }

    #[test]
    fn pool_ages() {
        let mut p = Pool::default();
        p.create(Event { id: 0, ty: AIE_WEPFIRE, duration: 0.05, pos: [0.0; 3], range_sq: Range::Exact(100.0), owner: 1, visible: false, userdata: Some(0) });
        assert_eq!(p.inuse[0].duration, MIN_DURATION);
        let h = event_walks(&p, [5.0, 0.0, 0.0], 9, event_mask(4, true, false), 1.0, true, &|_| false);
        assert!(matches!(h, Heard::Found { ty: AIE_WEPFIRE, .. }));
        // its own shot is not heard
        assert_eq!(event_walks(&p, [5.0, 0.0, 0.0], 1, MASK_ALL, 1.0, true, &|_| false), Heard::None);
        // a comrade's footstep at any range: false, nothing done; an enemy's within the bound: not known
        let k = Consts { foot_lo: 30.0, foot_hi: 60.0, foot_speed: None, foot_soil: None, voice_dur: None, visible_factor: None };
        let mut q = Pool::default();
        q.create(own_event(&k, 3, [10.0, 0.0, 0.0], true, false, false).unwrap());
        assert_eq!(event_walks(&q, [0.0; 3], 9, MASK_ALL, 1.0, true, &|o| o == 3), Heard::None);
        assert!(matches!(event_walks(&q, [0.0; 3], 9, MASK_ALL, 1.0, true, &|_| false), Heard::Maybe { .. }));
        assert_eq!(event_walks(&q, [0.0; 3], 9, MASK_ALL, 1.0, false, &|_| false), Heard::None);
        p.tick(0.06);
        assert_eq!(p.inuse.len(), 1);
        p.tick(0.06);
        assert!(p.inuse.is_empty());
    }
}

/// Every event `CAiEvent::GetNextEvent` answers on one list from its start, in order (no seen bits: the caller
/// drops the ones a HandleEvent marked), with its distance squared -- the walk's HandleEvent calls until one answers
/// true. Ranges as recorded (`Range::Exact`); a bounded one is answered when its bound reaches.
pub fn answered(list: &[Event], pos: [f32; 3], mask: u32, owner: u32, scale: f32) -> Vec<(usize, f32)> {
    let mut v = vec![];
    for (i, e) in list.iter().enumerate() {
        if mask & (1u32 << (e.ty as u32 & 31)) == 0 || e.owner == owner {
            continue;
        }
        let d = [e.pos[0] - pos[0], e.pos[1] - pos[1], e.pos[2] - pos[2]];
        let dist_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let r = e.range_sq.sq();
        if r == 0.0 || dist_sq < r * scale {
            v.push((i, dist_sq));
        }
    }
    v
}
