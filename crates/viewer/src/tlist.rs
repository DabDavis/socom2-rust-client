//! Lane sense4: the target lists LIVE in the free loop -- CEntity::UpdateTargetList (`sim::tlist::Lists::update`,
//! held to the records by `tests/tlist_record.rs`) once a frame at PreTickAll, before any PreTick and so before
//! CollidePlayers, over CEntity::m_list in the game's creation order: the turrets LoadTurrets made (before any SEAL:
//! `sim::hookups::turret_ents`, held to the records' E lines by `tests/turret_ents.rs`), then the walk's census of
//! SEALs (the player among them where the census has it). Entity ids: a turret its place, a SEAL the turrets' count
//! plus its census place.
//!
//! The flags each frame from what writes them: a turret upd/inc/alive (made so, never changed offline); the player
//! upd/inc; an AI SEAL asleep (SetSleeping(true): SetUpdateTargetList(false), SetIncludeInTargetList(false)) out of
//! both, awake in both; a dead SEAL m_isAlive 0 and its upd off (the death's SetUpdateTargetList(false)). The flag
//! changes go in as the calls that made them in m_list order (the record test's rule: a frame with two additions
//! takes them in that order -- the game's is the order of the SetSleeping(false) calls, which the walk makes in its
//! census order too). Seeded at the first frame as every record's first `I` line has it: m_target_inc every entity,
//! in m_list order, every flag on (the changes since creation then applied as calls).
//!
//! Refused (the lists then answer `Err` with the reason, and every consumer refuses rather than guessing): an AI SEAL's
//! death's END (lane n50: the corpse stays in the lists, its update off, until PostMortemPreTick's m_6f0 reaches
//! times[3], the mission's recycle_time -- that drop, the fade and RecycleEntity are not modelled; lane n29: a remote
//! SEAL has no fade, `SealIn::remote`; lane n36: nor the player), a turret whose yaw joint or fire point was not found (its m_posW), and anything
//! `Lists::update` refuses.

use sim::tlist::{Ent, Lists, ENT_TYPE_SEAL};

/// CEntity's constructor's m_max_target_range_sq (ent_main.cpp: 5000 squared) -- every SEAL's.
const SEAL_RANGE_SQ: f32 = 25_000_000.0;
const ENT_TYPE_TURRET: i32 = 3;

#[derive(Default)]
pub(crate) struct Live {
    pub lists: Lists,
    pub turrets: Vec<sim::hookups::TurretEnt>,
    /// the flags (upd, inc) as the last frame left them, by entity id
    prev: Vec<(bool, bool)>,
    pub seeded: bool,
    pub frames: u32,
    /// the first thing refused: the lists stop there
    pub refused: Option<String>,
    /// the branches taken (removals, additions, robins) for the bench's line
    pub branches: [usize; 3],
    /// every list as the frame's AI work reads it: this frame's update (lane n50; `Live::tick`), none on the first frame
    last: Option<std::collections::HashMap<u32, Vec<sim::tlist::Tgt>>>,
    /// lane sense4: by census place, the AIs whose sightings stopped being computable (sticky; see [`Live::ai_sight`])
    pub sight_lost: std::collections::BTreeMap<usize, String>,
    /// (lane aibody15) m_targetThreat.m_goal as each AI's SensorTick last wrote it (`Err`: an input not computed)
    pub threat_goal: std::collections::BTreeMap<usize, Result<f32, String>>,
    /// lane sense5: the census SEALs as this frame's update read them (the hearing's places)
    pub ins: Vec<SealIn>,
    /// (lane n48) `data_0066B008`: the enemy's first SetTarget on a SEAL-side target said ENEMY_AWARE (once a mission)
    aware_said: bool,
    /// (lane n50) theMission's `ai_params.recycle_time` (`sim::handle::recycle_time`); None: mission.rdr not read
    pub recycle_time: Option<f32>,
    /// (lane n50) by census place, a dead AI's m_6f0 (PostMortemPreTick's `+= dT` each tick after the death)
    dead_for: std::collections::BTreeMap<usize, f32>,
    /// (lane aibody2) the AIs' cone tests made live (an enemy within range) and how many perceived nothing
    pub cone_tests: usize,
    /// (lane aibody3) the sensor rays' pool (CDiPool) and each (AI, target) CTarget's slot by census places
    pub pool: sim::dipool::Pool,
    pub slots: std::collections::BTreeMap<(usize, usize), sim::rayframe::Slot>,
    /// (lane aibody3) the frame's registered rays' hits, by DiIntersect index
    hits: Vec<Option<Vec<sim::vis::Hit>>>,
    /// (lane aibody4) by census place, the reactions OnSetTargetVisible / SetTarget asked of the AI that are not applied
    /// here (sticky, for the bench): the callouts' sounds and order anim (func_00605770, EnemyCallout), the sighting
    /// counted on the target's stats (IncrTimesSeen), sound 64, the squad's sound 63 -- none of them writes the AI's
    /// alertness, its CTargets or its own target. What does is applied (SetAiAware, the react test's draw, the own
    /// target's writers, SetTarget(best)) or refuses the AI's sightings ([`Live::sight_lost`]).
    pub unapplied: std::collections::BTreeMap<usize, std::collections::BTreeSet<String>>,
    /// (lane n48) func_00605770's order anims past func_00571010's band test: (census, func_00609530(0)'s draw, the
    /// band) -- the caller hands them to the AI's controller as `Effect::OrderAnim` (func_00571150 at the body's turn).
    /// (lane n50) The draw `None`: not yet taken -- the caller takes it at the AI's PrePostTick (see `sight`)
    pub orders: Vec<(usize, Option<i32>, i32)>,
    /// (lane aibody4) each AI's own target (CAiTarget at the controller's 0x67C) as its writers here left it
    pub own: std::collections::BTreeMap<usize, Own>,
    /// (lane aibody4) EnemyCallout's first call for (the caller's team, the target): the squad told (Notify(0) ->
    /// ShareTarget) -- the callers this frame, read by the hearing (the sighting sound's AIE_VOICE event) and the squad
    pub told: Vec<(usize, u32, usize)>,
    /// (lane aibody16) a Navy SEAL's SetTarget's ChooseWeapon (seal_ai.cpp 0x566540: the hint by the target's range, mode
    /// 1) queued -- (census, CTarget::GetRange) -- for the caller to run on the AI's body's kit after the pass
    pub navy_choose: Vec<(usize, f32)>,
    /// (lane aibody16) the Navy SetTargets made (census, target census), for the bench
    pub navy_set: Vec<(usize, usize)>,
    /// (lane aibody8) each target's m_UnitsSeenBy (by census place): the squads' bits EnemyCallout set
    pub seen_by: std::collections::BTreeMap<usize, u32>,
    /// (lane aibody8) the voice events EnemyCallout made this frame (func_0055FEE0: the caller, its m_posW) -- the next
    /// hearing frame's to create before the event task ages the pool. (lane n50) With the sound's kind (func_0055FEE0's
    /// `event`, CreateAiEvent's userdata: HandleEvent's voice arm reads it): EnemyCallout's and the shot-at reaction's
    /// AIE_UNKNOWN 0, OnWeaponHit's enemy arm 2.
    pub voices: Vec<(usize, [f32; 3], u8)>,
    /// (lane aibody8) the own events the sightings wrote (SetAiEvent: census, kind, duration, place) -- the next hearing
    /// frame's to put in place before its EventTicks
    pub ai_events: Vec<(usize, u8, f32, [f32; 3])>,
    /// (lane aibody8) each caller's m_event_time[AIE_VOICE] (CreateAiEvent's rate test)
    pub voice_time: std::collections::BTreeMap<usize, f32>,
    /// (lane aibody4) SetTarget(best) calls that changed the AI's target (frame, AI, target) for the bench
    pub set_targets: Vec<(u32, usize, usize)>,
    /// (lane aibody3) the bench's counts: rays asked, registered, answered (a DiIntersect taken), sightings (seen),
    /// unperceived fades
    pub rays: [usize; 5],
    /// (lane aibody3) first sightings (frame, AI, target) for the bench
    pub sightings: Vec<(u32, usize, usize)>,
    /// (lane ai18) each AI's AttackTick words (SensorPreTick's first call): its trigger times, spray timer, fire parameters
    pub attack: std::collections::BTreeMap<usize, Attack>,
    /// (lane ai18) the AIs whose AttackTick stopped being computed (sticky): the game's stream then lacks its draws
    pub attack_refused: std::collections::BTreeMap<usize, String>,
    /// (lane ai22) the TARGET pushes AttackTick made this frame (CanPushAiState allowed them): applied to the controllers
    /// after the sensing pass (`Free::target_push`), before the AIs' Ticks
    pub target_pushes: Vec<(usize, bool)>,
    /// (lane aibody12) AttackTick's RELOAD pushes CanPushAiState allowed this pass (`Free::reload_push`, after the
    /// sensing pass with the TARGET/PURSUE ones)
    pub reload_pushes: Vec<usize>,
    /// (lane aibody12) ChooseWeapon's calls live (took an item, found none; lane aibody17: of the first, a change of item)
    pub choose_counts: [usize; 3],
    /// (lane ai18) AttackTick's exits counted: the spray, the let-go, out (no item), on past the head (the gate)
    pub attack_counts: [usize; 4],
    /// (lane ai18) AttackTicks skipped with no body made (its let-go's draws missing from the stream)
    pub attack_nobody: usize,
    /// (lane ai18) the let-go's effects on the body not applied here (sticky, said by the bench)
    pub attack_unapplied: std::collections::BTreeSet<String>,
    /// (lane ai19) the gate's own exits: func_005658D0 false (the trigger let go); (lane ai20) the cone tested, the
    /// cone failed (the trigger let go), the tail run
    pub attack_counts_gate: [usize; 4],
    /// (lane ai22) TARGET pushes made
    pub attack_counts_gate_push: usize,
    /// (lane ai26) AttackTick's callout block run, SensorPreTick's callout run, func_00565D30 at the timer's end
    pub attack_counts_callout: [usize; 3],
    /// (lane ai21) the tail run, FireWhenReady answered true, WillFireWeapon true (AttackTick fired)
    pub attack_counts_tail: [usize; 3],
    /// (lane aibody7) the player's own sightings
    pub player: PlayerSight,
}

/// (lane aibody7) The player's sightings (CSealCtrl's base SensorPreTick / SensorTick over its own list).
#[derive(Default)]
pub(crate) struct PlayerSight {
    /// the view cone its last PreTick set (CSealCtrl::UpdateViewCone)
    pub cone: Option<sim::sense::Cone>,
    /// why they stopped being computed (sticky)
    pub lost: Option<String>,
    /// m_targetSum as the last SensorTick left it, and as the frame's PreTick read it (the one before)
    pub sum: Option<u32>,
    pub sum_read: Option<u32>,
    /// the snoozer's view (ai_pre_tick runs before the player's PreTick): the cone and each list target's
    /// (census, m_visibility) as the last frame left them
    pub snap: Option<(sim::sense::Cone, Vec<(usize, f32)>)>,
    /// cone tests, rays asked, answered, seen; Notify(0)s (the Navy squad told)
    pub counts: [usize; 5],
    /// first sightings (frame, target)
    pub sightings: Vec<(u32, usize)>,
    /// the first ENEMY take (frame, target): from then m_targetSum and the squads' Notify(0) are refused -- the player's
    /// take is OPEN (tests/player_sight_record.rs: the records' visibility parts from ours by an exact x2 at first)
    pub enemy_take: Option<(u32, usize)>,
}

/// (lane aibody17) ChooseWeapon's change of item (seal_ai.cpp 0x563470): `CZKit::SetCurItemByIndex(best)` on the AI body's
/// kit ([`sim::kit::Body::set_cur_item`]: the item, its wait, ChangeItemModel's request, a fire mode cycled in when it
/// has none). Refused: a body whose m_zoomstate is 3 (the night-scope branch reads CWorld's m_night_mission and the
/// forced settings -- an AI body is never zoomed by its controller, so this is not met).
pub(crate) fn ai_change_item(play: &mut crate::play::Play, b: usize) -> Result<(), String> {
    if play.player.zoom.state == 3 {
        return Err("ChooseWeapon's SetCurItemByIndex on a body in zoom state 3 (the night scope's branch): not written".into());
    }
    play.player.body.set_cur_item(b as i32).map_err(|e| format!("ChooseWeapon's SetCurItemByIndex({b}): {e}"))
}

/// The game's stream as a [`sim::airand::Rand`].
struct G<'a>(&'a mut dyn FnMut() -> i32);
impl sim::airand::Rand for G<'_> {
    fn rand(&mut self) -> i32 {
        (self.0)()
    }
}

/// (lane ai18) An AI's AttackTick words: SEAL_AI_PARAMS' CAiTrigger (`m_734`..`m_748`, rolled at its making:
/// `sim::mstart::Made::trigger`), `m_spraytimer` (the constructor's 0) and `m_fire`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Attack {
    pub tr: sim::airand::Trigger,
    pub spray: f32,
    pub fire: sim::aifire::FireParams,
    /// (lane ai22) m_dicipline (CAiDecay at 0x70c: the constructor's 1, goal 1, linear): AttackTick's shot multiplies it
    /// (data_0064FE28), CSealCtrlAi::Tick's DecayTick runs it back ([`Live::dicipline_tick`]); GetAccuracyFactor's m_70c
    pub dicipline: sim::aware::Decay,
    /// (lane ai21) the body's kit's pulls already turned into rounds
    pub last_shots: u32,
    /// (lane ai26) m_770 (the last callout's clock: the constructor's 0; AttackTick's callout block and SensorPreTick's
    /// write it -- [`Live::sense_callout`])
    pub m770: f32,
}

/// (lane ai18) What AttackTick reads of the AI that the target lists do not hold.
pub(crate) struct AttackIn<'a> {
    pub navy: bool,
    pub dt: f32,
    /// theMission.m_time (GetTimeSinceLastSighting's clock)
    pub clock: f32,
    /// the stack's states top first (kind, m_flags where carried); None: no stack
    pub states: Option<Vec<(i32, Option<u32>)>>,
    /// (lane ai21) its body (the follower's Play: its kit, its aim, its weapon state, CanFire): None -- no body
    pub body: Option<&'a mut crate::play::Play>,
    /// the game's stream (newlib's rand: RollTime's draws)
    pub rand: &'a mut dyn FnMut() -> i32,
    /// (lane ai19) the gate's tunings (OVL2: [`sim::airand::GateConsts`]); None: not read
    pub k: Option<sim::airand::GateConsts>,
    /// (lane ai19) the AI's controller (its stack's words, the script state's, m_aware, the sleep bits)
    pub ctl: Option<&'a sim::aitask::Ctl>,
    /// (lane ai19) the AI maps: `AiMaps.GetRegionTypeContainer(6, m_mapLocValid)` over the cell they give the AI's place
    /// in the list this frame (off the maps m_mapLocValid is the last cell it held: not carried, refused)
    pub maps: Option<&'a sim::aimap::AiMaps>,
    /// (lane ai20) the controller's goal (`Ctl::goal`, a copy the caller writes back): the let-go's ClearGoal(GOAL_SHOOT),
    /// the cone's SetGoalDir(4)
    pub goal: Option<&'a mut sim::goal::Goal>,
    /// (lane ai20) the AI's facing: its node matrix's `-m[2][0], -m[2][2]` (None: the body not posed)
    pub face: Option<[f32; 2]>,
    /// (lane ai20) a census SEAL's GetTargetPosW (its spinehi part through its node), m_velW and m_state
    pub spot: Option<&'a mut dyn FnMut(usize) -> Result<([f32; 3], [f32; 3], u32), String>>,
    /// (lane ai20) func_0055F0A0's spread inputs: data_0064FE60[data_0066AFD8][0] (the difficulty row's first figure)
    pub row0: Option<f32>,
    /// (lane ai20) GetAccuracyFactor's m_d4 (m_aiParams.accuracy: the merged params, or ai::PARAM_ACCURACY's) and m_70c
    /// (m_dicipline's value: the constructor's 1, goal 1 -- DecayTick keeps it there -- until OnWeaponHit, OnStunDamage
    /// or a shot of AttackTick's multiplies it: then refused)
    pub acc: Result<(f32, f32), String>,
    /// (lane ai20) an item's muzzle velocity (ZWEAPON's: CZWeapon::GetMuzzleVelocity, LeadTargetG's shot speed)
    pub muzzle: Option<&'a dyn Fn(u8) -> Option<f32>>,
    /// (lane ai26) func_00565110's: the grenade table and func_00572190's wait (OVL2), and whether a round has hit the
    /// AI (OnWeaponHit's m_40c: then not carried; None: no combat)
    pub grenade: Option<sim::airand::GrenadeConsts>,
    pub hit: Option<bool>,
}

/// (lane aibody4) The AI's own target: CAiTarget's words ([`sim::target::Target`]) and its aim bits (func_0060A6A0's
/// m_aimBits, [`sim::seen::AimTarget`]).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Own {
    pub t: sim::target::Target,
    pub aim: sim::seen::AimTarget,
    /// (lane ai21) CAiTarget's m_40 (the wide shots left) and m_aim_noise: None while it is m_44 (the constructor's
    /// `ceil(data_006510F0 * func_005750D0(2))`, OnSetVisible(true)'s and SetTarget's copy on a change)
    pub n40: Option<i32>,
    pub noise: [f32; 3],
    /// (lane n50) CAiTarget's m_44 as the controller last wrote it (its m_6c0: the target sits at 0x67C) -- None while
    /// the constructor's count stands. InitAiBrain's Navy arm writes 0 (the caller's `ctor`), func_00565D30 on a valid
    /// own target `m_navyseal ? 0 : data_006501F0` (4), a one-mode kind 101 `data_006501F8` (2)
    pub n44: Option<i32>,
}

/// (lane aibody4) What OnSetTargetVisible and SensorTick's SetTarget read and write on the AI's side.
pub(crate) struct Side<'a> {
    /// m_aware (SetAiAware's)
    pub aware: &'a mut sim::aware::Aware,
    pub navy: bool,
    pub team: u32,
    /// SetAiAware's -1 delay (data_0064FE60[difficulty][5])
    pub delay: Option<f32>,
    /// m_aiParams.target_delay as InitAiBrain left it (the difficulty's scale, clamped)
    pub target_delay: Option<f32>,
    /// theMission's clock
    pub clock: f32,
    /// a target SEAL's (AiStateIs(AI_STATE_RUSH), GetWeaponState()) -- read only where the 0x400 mark asks it
    pub kit: &'a dyn Fn(usize) -> Result<(bool, i32), String>,
    /// a target SEAL's m_posW and its node's row 2 (func_0060B7F0's facing)
    pub body: &'a dyn Fn(usize) -> Option<([f32; 3], [f32; 3])>,
    /// `Rfloat(0, 1) <= p`: one draw of the game's rand (SensorChance)
    pub chance: &'a mut dyn FnMut(f32) -> bool,
    /// (lane aibody8) the AI's top state (None: the stack not known) -- EnemyCallout's func_00559000
    pub top: Option<i32>,
    /// (lane aibody8) one raw draw of the game's rand (Rfloat's)
    pub draw: &'a mut dyn FnMut() -> Option<i32>,
    /// (lane aibody15) the AI's stack holds AI_STATE_STUNRESPONSE (m_stateStack.m_10's bit 28: a friend's threat not
    /// summed); None: the stack not known
    pub stun: Option<bool>,
    /// (lane n48) the AI's own body's GetStance(true) (func_00605770's order test); None: no body
    pub own_stance: Option<Result<i32, String>>,
    /// (lane n48) a SEAL's m_posW, m_quat and m_velW as the sensing pass reads them (EnemyCallout's clock)
    pub motion: &'a dyn Fn(usize) -> Option<([f32; 3], [f32; 4], [f32; 3])>,
    /// (lane n48) CQuat::Apply on VU0 (program 0x50)
    pub apply: &'a mut dyn FnMut(&sim::body::Quat, [f32; 3]) -> Option<[f32; 3]>,
}

/// (lane n48) A friend on the AI's list as CSealCtrlAi::AcquireAiAware reads it (SensorPreTick's `else if (ai)`).
pub(crate) struct Friend {
    pub census: usize,
    /// its CSealCtrlAi's m_aware as the pass has it (the AIs before this one already sensed); Err: not known
    pub aware: Result<sim::aware::Aware, String>,
    pub navy: bool,
}

/// (lane n48) What SensorPreTick's AcquireAiAware reads besides the AI's own side: the friends with an AI (the player's
/// GetSealCtrlAi is 0: not listed), the AI maps, and the AI's view cone as this frame's UpdateViewCone left it.
pub(crate) struct Acquire<'a> {
    pub friends: &'a [Friend],
    pub maps: Option<&'a sim::aimap::AiMaps>,
    pub cone: &'a mut dyn FnMut() -> Result<sim::sense::Cone, String>,
}

/// (lane n48) AcquireAiAware's statics (OVL2 0x650318-0x650378, read from r0001's image): the share of a sure other's
/// alertness passed on, the reach per second of the other's band, the nearest reach (squared), the line's visibility a
/// sight needs, the eye's height; and each band's hand signal (range squared, signal, chance) at 0x650330.
const ACQ_SHARE: f32 = 0.95;
const ACQ_RATE: f32 = 100.0;
const ACQ_NEAR_SQ: f32 = 40000.0;
const ACQ_LINE: f32 = 0.5;
const ACQ_EYE: f32 = 15.0;
const ACQ_SIGNAL: [(f32, u32, f32); 5] = [(0.0, 0, 0.0), (0.0, 0, 0.0), (2500.0, 0, 0.25), (22500.0, 5, 0.5), (22500.0, 0, 0.0)];

/// A census SEAL as the lists read it this frame.
#[derive(Clone)]
pub(crate) struct SealIn {
    pub pos: [f32; 3],
    pub team: u32,
    pub alive: bool,
    pub player: bool,
    pub asleep: bool,
    /// (lane aibody9) m_update_targetlist and m_include_in_targetlist as the suspended state leaves them (SetSleeping's
    /// are `asleep`'s)
    pub upd: bool,
    pub inc: bool,
    /// (lane n29) another console's SEAL (a CRemoteCtrl, no CSealCtrlAi): dead, it has no corpse's fade (m_6f0 is the AI
    /// controller's) and keeps its flags -- CZSealBody::Destroy's dead remote stays in the lists, updating and included
    /// (ctc4/1's `[sn] E 4294967295 2 1 1 0 0` and `L 102 n 1 4294967295` to the record's end)
    pub remote: bool,
    /// (lane n50) m_aibit5 -- the entry's `nofade`, or a Navy SEAL (InitAiBrain); `None`: not read. CSealCtrlAi::
    /// PostMortemPreTick does nothing while it is set: the corpse stays in the lists, unfaded
    pub nofade: Option<bool>,
}

impl Live {
    pub(crate) fn new(turrets: Vec<sim::hookups::TurretEnt>) -> Live {
        let refused = turrets
            .iter()
            .find(|t| t.pos.is_none())
            .map(|t| format!("the turret {}'s m_posW (its yaw joint or fire point not found)", String::from_utf8_lossy(&t.name)));
        Live { turrets, refused, ..Default::default() }
    }

    /// (lane aibody5) Whether the AI at census `ai`'s target list (as the last update left it) holds the entity `id`
    /// (CTargets::FindTarget's answer); None: no list.
    pub(crate) fn in_list(&self, ai: usize, id: u32) -> Option<bool> {
        Some(self.last.as_ref()?.get(&self.seal_id(ai))?.iter().any(|t| t.id == id))
    }

    /// A census SEAL's entity id.
    pub(crate) fn seal_id(&self, census: usize) -> u32 {
        (self.turrets.len() + census) as u32
    }

    /// (lane n36) RemoteRespawn's ReCreate on the census SEALs `ins` marks (`which`: the player, or the LAN's remote SEAL):
    /// ~CEntity's SetIncludeInTargetList(false) queues the removal, the constructor leaves the flag 0 and the create's
    /// SetIncludeInTargetList(true) takes the removal back off the queue while the SEAL is still in m_target_inc --
    /// the statics as they were, m_list untouched; the constructor's m_targets is empty, so its next OnUpdateTargetList
    /// rebuilds (ckl1's 2120: `o 102 .. r 1` and `o 3 .. r 1`). Its update flag is the constructor's 1, as before.
    pub(crate) fn recreate(&mut self, which: impl Fn(&SealIn) -> bool) {
        let Some(j) = self.ins.iter().position(which) else { return };
        let id = self.seal_id(j);
        self.lists.targets.entry(id).or_default().clear();
        // its CTargets with them: the flags (0x200 seen) and the rays' requests (CTarget's destructor's)
        let mine: Vec<(usize, usize)> = self.slots.keys().filter(|k| k.0 == j).copied().collect();
        for k in mine {
            if let Some(mut sl) = self.slots.remove(&k) {
                self.pool.drop(&mut sl.ray);
            }
        }
    }

    /// (lane n49) The player's targets as func_005AB1C0 walks them (CheckDIShoot's assist): the list's order, each entry's
    /// census place (None: a turret -- TargetSeal null) and its CTarget's flags (0 with none made). None: the player's
    /// sightings stopped being computed (its flags not known).
    pub(crate) fn assist_list(&self, me: usize) -> Option<Vec<(Option<usize>, u32)>> {
        if self.player.lost.is_some() {
            return None;
        }
        Some(
            self.lists
                .list(self.seal_id(me))
                .iter()
                .map(|tg| {
                    let j = self.census_of(tg.id).filter(|&j| j < self.ins.len());
                    (j, j.and_then(|j| self.slots.get(&(me, j))).map_or(0, |sl| sl.flags))
                })
                .collect(),
        )
    }

    /// The census place of an entity id (None: a turret).
    pub(crate) fn census_of(&self, id: u32) -> Option<usize> {
        (id as usize).checked_sub(self.turrets.len())
    }

    /// UpdateTargetList for this frame (PreTickAll's) over the turrets and the census's SEALs.
    pub(crate) fn tick(&mut self, seals: &[SealIn], dt: f32) {
        self.ins = seals.to_vec();
        if self.refused.is_some() {
            return;
        }
        // (lane n50) `last` is the list the frame's AI work reads (SensorPreTick, OnSetTargetVisible's copy, AttackTick,
        // the shares): THIS frame's update -- the record's `[ai] <id> T cone` lists at frame f carry m_distSq from the
        // `[sim] S` places of f - 1, and AttackTick's aim (the own target's m_vec, copied at the last sighting) the
        // sighting frame's update (cb-shoot-5 1547: SEAL 6's SetGoalDir(4) z -76.33 from S 1545; the last update's
        // -77.04 put its turn throttle at twice the record's). PreTickAll runs UpdateTargetList before every PreTick
        // (ent_main.cpp); the earlier reading here (the AI pre-tick before it) is not the record's. Set after the
        // update below; `N50_LIST_LAST=1` keeps the old (before it). The first frame still has none.
        let had = self.seeded;
        let old_last = std::env::var("N50_LIST_LAST").is_ok();
        if old_last {
            self.last = self.seeded.then(|| self.lists.targets.clone());
        }
        let mut ents: Vec<Ent> = self
            .turrets
            .iter()
            .enumerate()
            .map(|(i, t)| Ent {
                id: i as u32,
                ty: ENT_TYPE_TURRET,
                upd: true,
                inc: true,
                alive: true,
                team: t.team,
                pos: t.pos.unwrap_or_default(),
                max_range_sq: t.max_range_sq,
            })
            .collect();
        for (j, s) in seals.iter().enumerate() {
            // (lane n36) the player's death is CSealCtrl::OnDeath's: no flag cleared (only CSealCtrlAi::OnDeath's
            // SetUpdateTargetList(false)) and no fade (the AI controller's PostMortemPreTick) -- it stays in the lists,
            // updating and included, m_isAlive 0 (ckl1/1's 1157: `[sn] E 102 2 1 1 0`)
            // (lane n50) an AI's corpse: CSealCtrlAi::OnDeath's SetUpdateTargetList(false), still included until its
            // PostMortemPreTick (each tick after the death, after this update: `m_6f0 += dT` while appCamera->m_bc)
            // reaches times[3] (recycle_time) and calls SetIncludeInTargetList(false) -- then FadeToward and
            // RecycleEntity take it off m_list. Its first PostMortemPreTick is the tick after the death's, so the
            // timer this update reads is the earlier ticks' dTs. Neither that drop nor the fade is modelled: refused
            // there (and the arm's conditions -- nofade's m_aibit5, the group, a respawn count, aiEnabled -- are not
            // read: each only delays or stops the drop, and nothing before it differs)
            let corpse = !s.alive && !s.remote && !s.player;
            // (lane n50) PostMortemPreTick's arm is `!m_aibit5 && aiEnabled && !InGroup()`: a nofade SEAL's corpse (M51's
            // Road1-6: vehicles.rdr `nofade 1`) never drops -- corpseC's record keeps Road1 included (`[sn] E 6 2 0 1 0`)
            // and m_list unchanged to its end. Control N50_FADE_ALL=1
            let nofade = match s.nofade {
                Some(b) => b && std::env::var_os("N50_FADE_ALL").is_none(),
                None if corpse => {
                    self.refused = Some(format!("SEAL {j} died (its m_aibit5 -- the entry's nofade -- not read)"));
                    return;
                }
                None => false,
            };
            if corpse && !nofade {
                let Some(rt) = self.recycle_time else {
                    self.refused = Some(format!("SEAL {j} died (the mission's recycle_time not read)"));
                    return;
                };
                let t = self.dead_for.entry(j).or_insert(0.0);
                if *t >= rt {
                    self.refused = Some(format!(
                        "SEAL {j}'s corpse leaves the target lists (m_6f0 {t} >= recycle_time {rt}: the drop, the fade and \
                         RecycleEntity not modelled)"
                    ));
                    return;
                }
                *t += dt;
            }
            let on = s.player || !s.asleep;
            ents.push(Ent {
                id: self.seal_id(j),
                ty: ENT_TYPE_SEAL,
                upd: on && s.upd && !corpse,
                inc: on && s.inc,
                alive: s.alive,
                team: s.team,
                pos: s.pos,
                max_range_sq: SEAL_RANGE_SQ,
            });
        }
        if !self.seeded {
            // every record's first frame: m_target_inc every entity in m_list order, the lists not yet made
            self.lists.inc = ents.iter().map(|e| e.id).collect();
            self.prev = vec![(true, true); ents.len()];
            self.seeded = true;
            if std::env::var("SN4_TRACE").is_ok() {
                for e in &ents {
                    eprintln!("[sn4] E {} {} {} {} {} {:08x} {:?} {}", e.id, e.ty, e.upd as u8, e.inc as u8, e.alive as u8, e.team, e.pos, e.max_range_sq);
                }
            }
        }
        if self.prev.len() != ents.len() {
            self.refused = Some(format!("the census changed size ({} entities, {} before): a SEAL made mid-run", ents.len(), self.prev.len()));
            return;
        }
        for e in &ents {
            let (upd, inc) = self.prev[e.id as usize];
            self.lists.set_update(e.id, upd, e.upd);
            self.lists.set_include(e.id, inc, e.inc);
            self.prev[e.id as usize] = (e.upd, e.inc);
        }
        match self.lists.update(&ents) {
            Ok((b, _)) => {
                self.branches[match b {
                    sim::tlist::Branch::Removed => 0,
                    sim::tlist::Branch::Added => 1,
                    _ => 2,
                }] += 1;
                self.frames += 1;
                if std::env::var("SN4_TRACE").is_ok() && self.frames <= 40 {
                    eprintln!("[sn4] frame {}: {b:?} rr {} {} inc {}", self.frames, self.lists.rr_first, self.lists.rr_count, self.lists.inc.len());
                }
            }
            Err(e) => self.refused = Some(format!("UpdateTargetList: {e}")),
        }
        if !old_last {
            self.last = had.then(|| self.lists.targets.clone());
        }
    }

    /// (lane n50) `CleanupDiPool(seal)` (seal_sensors.cpp, OVL2 0x5CC8A0), CSealCtrlAi::OnDeath's last call: the dying
    /// SEAL's own requests released (`CDiPool::Release`: state 1, no DiIntersect), then for each target in ITS list the
    /// target's CTarget for it (`FindTarget`) unhooked -- its request dropped, m_unk28 0. Before this a ray another SEAL had
    /// asked at the corpse stayed queued, was registered a frame later and never taken (SensorPreTick skips a dead target):
    /// cb-shoot-5's pool rotation after SEAL 7's death at 1530. A turret in the list: its CTarget's request is the turret's
    /// own sensing (veh_turret.cpp), not modelled -- none of the records' turrets asks rays.
    pub(crate) fn cleanup_di_pool(&mut self, census: usize) {
        if self.refused.is_some() || !self.seeded {
            return;
        }
        let me = self.seal_id(census);
        self.pool.release(me);
        let ids: Vec<u32> = self.lists.list(me).iter().map(|t| t.id).collect();
        for id in ids {
            let Some(j) = self.census_of(id) else { continue };
            if !self.lists.list(id).iter().any(|t| t.id == me) {
                continue;
            }
            if let Some(sl) = self.slots.get_mut(&(j, census)) {
                self.pool.drop(&mut sl.ray);
            }
        }
    }

    /// The census SEAL's target list (its m_targets in order: entity ids and m_distSq), as the last update left it.
    pub(crate) fn list_of(&self, census: usize) -> Result<Vec<(u32, f32)>, String> {
        if let Some(r) = &self.refused {
            return Err(r.clone());
        }
        if !self.seeded {
            return Err("the target lists not yet made".into());
        }
        Ok(self.lists.list(self.seal_id(census)).iter().map(|t| (t.id, t.dist_sq)).collect())
    }

    /// The census SEALs in `census`'s list, in its order (turrets left out).
    pub(crate) fn seal_order(&self, census: usize) -> Result<Vec<usize>, String> {
        Ok(self.list_of(census)?.into_iter().filter_map(|(id, _)| self.census_of(id)).collect())
    }
}

impl Live {
    /// The census SEAL's list as SensorPreTick reads it (this frame's UpdateTargetList: lane n50): census places of the
    /// SEALs in it and their m_distSq (turrets left out). Err: refused, or the first frame (no list before it).
    pub(crate) fn last_seals(&self, census: usize) -> Result<Vec<(usize, f32)>, String> {
        if let Some(r) = &self.refused {
            return Err(r.clone());
        }
        let last = self.last.as_ref().ok_or("no target list before this frame")?;
        Ok(last
            .get(&self.seal_id(census))
            .map(|v| v.iter().filter_map(|t| Some((self.census_of(t.id)?, t.dist_sq))).collect())
            .unwrap_or_default())
    }
}

impl crate::Scene {
    /// The player's m_targetSum as this frame's PreTick reads it (lane aibody7): the last frame's SensorTick's count of
    /// its list's enemies flagged seen (`Live::player_sense_tick`), the constructor's 0 before the first; Err once the
    /// player's sightings stopped being computed.
    pub(crate) fn player_target_sum(&mut self, _p: &crate::play::Play) -> Result<u32, String> {
        let live = self.tlive.as_ref().ok_or("the target lists not set up")?;
        if let Some(r) = &live.player.lost {
            return Err(format!("the player's sightings: {r}"));
        }
        // (lane aibody8) the take past an enemy's answer is held (visual_sens 2, sense::PLAYER_VISUAL_SENS): no refusal there
        Ok(live.player.sum_read.unwrap_or(0))
    }

    /// Lane sense4: the census SEAL's live target list as `collide::collide_one`'s order (its Seen ids: census + 1).
    pub(crate) fn live_order(&self, census: usize) -> Result<Vec<u32>, String> {
        let l = self.tlive.as_ref().ok_or("the target lists not set up")?;
        Ok(l.seal_order(census)?.into_iter().map(|j| j as u32 + 1).collect())
    }
}

impl Live {
    /// Lane sense4: the AI at `census`'s sightings this frame while computable. CSealCtrlAi::SensorPreTick asks a ray
    /// only for a target _GetTargetPerception passes, and that needs the target within min(m_visrange², the camera's
    /// m_mid_plane²) by the list's m_distSq (the LAST frame's) -- an enemy (no team shared), alive, perceivable (a
    /// SEAL; a turret by TurretSensed), not dozing (an asleep SEAL is in no list). While none has been, no ray was
    /// asked, no target ever visible: OnSetTargetVisible made no sighting, no lost event, no SetAiAware -- the AI's
    /// sightings are computed: none (Ok). From the first such target, refused for good (the ray's answer, the cone
    /// test and the reactions after it are not live). `view` the AI's (InitAiBrain's: `Ctl::view`; m_visrange's value
    /// as set -- the reactions that scale it are not run here, and an AI whose controller refused is not asked).
    ///
    /// (lane aibody2) An enemy within range is asked of `perceive` (target census, its m_distSq): _GetTargetPerception's
    /// cone test on the AI's posed head and look and the target's neck and m_velW (the frame's start). One not
    /// perceived asks no ray and stays unseen (its visibility 0 decays to 0, OnSetTargetVisible(false) changes
    /// nothing): still computed. A perceived one refuses for good (its ray: the DI pool, line_left, answer, blend,
    /// on_visible -- not live).
    pub(crate) fn ai_sight(
        &mut self,
        census: usize,
        view: Option<&sim::sense::View>,
        team: u32,
        far: f32,
        seals: &[(u32, bool)],
        dt: f32,
        perceive: &mut dyn FnMut(usize, f32) -> Result<Option<([f32; 3], [f32; 3])>, String>,
        acq: &mut Acquire,
        side: &mut Side,
    ) -> Result<(), String> {
        if let Some(r) = self.sight_lost.get(&census) {
            return Err(r.clone());
        }
        let r: Result<(), String> = (|| {
            let v = view.ok_or("its view (InitAiBrain's SetViewRange) not set up")?;
            let last = match self.last_seals(census) {
                Ok(l) => l,
                Err(_) if self.seeded && self.last.is_none() => vec![],
                Err(e) => return Err(e),
            };
            // a CTarget gone from the list (its removal drops its ray: seal_sensors.cpp's `if (d) d->Drop()`)
            let gone: Vec<(usize, usize)> = self.slots.keys().filter(|k| k.0 == census && !last.iter().any(|(j, _)| *j == k.1)).copied().collect();
            for k in gone {
                if let Some(mut sl) = self.slots.remove(&k) {
                    self.pool.drop(&mut sl.ray);
                }
            }
            let mut range = v.visrange * v.visrange;
            let f = far * far;
            if f < range {
                range = f;
            }
            let me = self.seal_id(census);
            // CSealCtrlAi::SensorPreTick over the last list in its order: each living enemy's perception (_GetTargetPerception:
            // the range, the cone, a fast target ahead, a Navy SEAL's near behind) -- perceived: its ray asked; not: the
            // fade, its ray dropped, OnSetTargetVisible(false, no ray)
            for (j, d) in last {
                let Some(&(t, alive)) = seals.get(j) else { continue };
                if !alive {
                    continue;
                }
                if t & team != 0 {
                    // (lane n48) a friend's AI: AcquireAiAware(ai, false), in the list's order
                    if let Some(fr) = acq.friends.iter().find(|x| x.census == j) {
                        self.acquire_ai_aware(census, fr, acq.maps, &mut *acq.cone, side)?;
                    }
                    continue;
                }
                let p = if d <= range {
                    self.cone_tests += 1;
                    perceive(j, d).map_err(|e| format!("an enemy (census {j}) within its sight range, the perception refused: {e}"))?
                } else {
                    None
                };
                let sl = self.slots.entry((census, j)).or_default();
                let tid = self.turrets.len() as u32 + j as u32;
                if p.is_some() {
                    self.rays[0] += 1;
                }
                sim::rayframe::pre_tick(&mut self.pool, sl, p, me, tid, dt);
                if p.is_none() {
                    self.rays[4] += 1;
                    self.react(census, j, false, true, d, side)?;
                }
            }
            if let Some(l) = self.last.as_ref().and_then(|m| m.get(&self.seal_id(census))) {
                for tg in l {
                    if let Some(tu) = self.turrets.get(tg.id as usize)
                        && tu.sensed
                        && tu.team & team == 0
                        && tg.dist_sq <= range
                    {
                        return Err("a sensed turret within its sight range".into());
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = &r {
            self.sight_lost.insert(census, e.clone());
            // its CTargets' requests let go (no SensorTick will take them)
            let mine: Vec<(usize, usize)> = self.slots.keys().filter(|k| k.0 == census).copied().collect();
            for k in mine {
                if let Some(mut sl) = self.slots.remove(&k) {
                    self.pool.drop(&mut sl.ray);
                }
            }
        }
        r
    }

    /// (lane aibody3) target_pretick: the pool's first six live requests registered, each ray answered by `answer` (the
    /// world's delayed batch, character hits off, in index order).
    pub(crate) fn rays_pre_tick(&mut self, dt: f32, answer: &mut dyn FnMut(&[sim::dipool::Ray]) -> Vec<Vec<sim::vis::Hit>>) {
        let rays = self.pool.pre_tick(dt, &mut |_| true);
        self.rays[1] += rays.len();
        let hits = answer(&rays);
        self.hits = vec![None; self.pool.count.max(0) as usize];
        for (r, h) in rays.iter().zip(hits) {
            if let Some(x) = self.hits.get_mut(r.index) {
                *x = Some(h);
            }
        }
    }

    /// (lane aibody3) CSealCtrl::SensorTick's take for the AI at `census`: each CTarget with a registered ray -- its answer
    /// (func_0060AA20 with `inputs(target)`, the slot's visibility and flags), the blend, OnSetTargetVisible(seen, the ray:
    /// never fresh). A first sighting puts the AI in `reacted` (its reactions not applied).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ai_sense_tick(
        &mut self,
        census: usize,
        frame: u32,
        mats: &sim::material::Materials,
        w: &[[f32; 7]; 4],
        c: &sim::vis::Consts,
        inputs: &mut dyn FnMut(usize, f32, [f32; 3], [f32; 3]) -> Result<sim::sight::Inputs, String>,
        invisible: &dyn Fn(usize) -> bool,
        side: &mut Side,
    ) -> Result<(), String> {
        if let Some(r) = self.sight_lost.get(&census) {
            return Err(r.clone());
        }
        // CSealCtrl::SensorTick over the list in its order: each perceivable target's threat (func_0060B7F0, its flags
        // before this frame's take: the best of those already seen is the target), then its registered ray taken
        let list: Vec<sim::tlist::Tgt> = self.last.as_ref().and_then(|m| m.get(&self.seal_id(census)).cloned()).unwrap_or_default();
        let mut res = Ok(());
        let (mut best, mut seen_best) = (None, 0.0f32);
        // (lane aibody15) the sides' threats (m_targetThreat's goal): the enemies seen or heard (0x100, 0x400) and the
        // friends (negative) while the AI is not stunned -- SideThreat of each, summed, not below 0
        let (mut most, mut sum_e, mut ne, mut least, mut sum_f, mut nf) = (0.0f32, 0.0f32, 0i32, 0.0f32, 0.0f32, 0i32);
        let mut threat_why: Option<String> = None;
        for tg in &list {
            let Some(j) = self.census_of(tg.id) else {
                // a turret: SensorPerceivable's TurretSensed (its flags' bit 2 and not 0x10) -- not sensed, no worth
                if self.turrets.get(tg.id as usize).is_some_and(|t| t.sensed) {
                    threat_why.get_or_insert_with(|| format!("a sensed turret ({}) on the list: its worth (func_0060B7F0 on a turret) not written", tg.id));
                }
                continue;
            };
            let Some(s) = self.ins.get(j) else { continue };
            // SensorPerceivable: a living SEAL (the turrets' lists' entries are the turrets': not reached here)
            if !s.alive {
                continue;
            }
            let k = (census, j);
            let flags = self.slots.get(&k).map_or(0, |sl| sl.flags);
            if s.team & side.team == 0 {
                let Some((_, fwd)) = (side.body)(j) else {
                    res = Err(format!("the target (census {j})'s node (func_0060B7F0's facing) not posed"));
                    break;
                };
                let threat = sim::seen::threat(tg.dist_sq, true, flags, tg.vec, fwd);
                if !(threat < 0.0) && flags & (0x100 | 0x400) != 0 {
                    ne += 1;
                    sum_e += threat;
                    if threat > most {
                        most = threat;
                    }
                }
                if !(threat < 0.0) && flags & 0x200 != 0 && threat >= seen_best {
                    seen_best = threat;
                    best = Some((j, tg.vec, tg.dist_sq));
                }
            } else {
                let threat = sim::seen::threat(tg.dist_sq, false, flags, tg.vec, [0.0; 3]);
                if threat < 0.0 {
                    match side.stun {
                        Some(false) => {
                            sum_f += threat;
                            nf += 1;
                            if threat < least {
                                least = threat;
                            }
                        }
                        Some(true) => {}
                        None => {
                            threat_why.get_or_insert_with(|| "a friend's threat: the AI's stack (STUNRESPONSE) not known".into());
                        }
                    }
                }
            }
            if self.slots.get(&k).is_none_or(|sl| sl.ray == 0) {
                continue;
            }
            let d = tg.dist_sq;
            let hits = &self.hits;
            let sl = self.slots.get_mut(&k).unwrap();
            let mut inp = |a: [f32; 3], b: [f32; 3]| {
                let r = inputs(j, d, a, b);
                if std::env::var("AB_RAYS").is_ok() {
                    eprintln!("[ab] ray in {census}->{j}: {r:?}");
                }
                r
            };
            // m_invisible: the mission's filter's 0x2000 for the player, InitAiBrain's theMission+0x140 for a Navy AI (both 0
            // offline: false) -- the target's as the caller has it
            let r = sim::rayframe::take(&mut self.pool, sl, &|i| hits.get(i).cloned().flatten(), mats, &mut inp, w, c, invisible(j));
            match r {
                Ok(Some(Some(a))) => {
                    self.rays[2] += 1;
                    if std::env::var("AB_RAYS").is_ok() {
                        eprintln!("[ab] ray f{frame} {census}->{j}: d {:.0} left {} x {} vis {} seen {} age {}", d.sqrt(), a.left, a.x, a.vis, a.seen, a.age);
                    }
                    let was = sl.flags & 0x200 != 0;
                    if a.seen {
                        self.rays[3] += 1;
                        if !was {
                            self.sightings.push((frame, census, j));
                        }
                    }
                    if let Err(e) = self.react(census, j, a.seen, false, d, side) {
                        res = Err(e);
                        break;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    res = Err(format!("the ray's answer for census {j}: {e}"));
                    break;
                }
            }
        }
        // SetTarget(best): CSealCtrlAi's (the same entity: nothing; CanAttack a SEAL's true) -- CAiTarget::SetTarget's copy
        // and stamps, bit 17 cleared; a Navy SEAL's ChooseWeapon refused; another's first sight of the player's side the
        // squad's sound 63 (not applied)
        if res.is_ok()
            && let Some((j, vec, _)) = best
        {
            res = self.set_target(census, j, vec, frame, side);
        }
        if let Err(e) = &res {
            self.sight_lost.insert(census, e.clone());
        }
        let side_threat = |most: f32, sum: f32, n: i32, other: i32| -> f32 {
            let k = if other < n { n / (other + 1) + 1 } else { 1 };
            let mut r = most * k as f32;
            r += if n > 0 { sum / n as f32 } else { most };
            r
        };
        let goal = match (&res, threat_why) {
            (Err(e), _) => Err(e.clone()),
            (_, Some(w)) => Err(w),
            _ => {
                let mut sum = side_threat(most, sum_e, ne, nf);
                sum += side_threat(least, sum_f, nf, ne);
                Ok(if sum < 0.0 { 0.0 } else { sum })
            }
        };
        self.threat_goal.insert(census, goal);
        res
    }

    /// (lane aibody3) target_post_tick.
    pub(crate) fn rays_post_tick(&mut self) {
        self.pool.post_tick();
    }

    /// (lane aibody3) Whether the AI at `ai` sees the SEAL at `target` (its CTarget's 0x200, all census places): None
    /// while that AI's sightings are not computed (refused, or the lists not live); Some(false) for a target never
    /// perceived (no CTarget slot: its flags the constructor's).
    pub(crate) fn seen(&self, ai: usize, target: usize) -> Option<bool> {
        if self.refused.is_some() || !self.seeded || self.sight_lost.contains_key(&ai) {
            return None;
        }
        Some(self.slots.get(&(ai, target)).is_some_and(|s| s.flags & 0x200 != 0))
    }
}

impl Live {
    /// (lane ai18) CSealCtrlAi::AttackTick at SensorPreTick's start for the AI at `census` (seal_ai.cpp, OVL2 0x563E10):
    /// the spray (func_005659E0), the head (`sim::aifire::attack_head`, held by attackhead_record: the stack's bit 2,
    /// the item, the own target found and held, the DI pool's budget); a let-go (func_00565B80) rolls the trigger times
    /// on the game's stream and lets the body's kit's trigger go (its weapon state, the aim point dropped and
    /// GOAL_SHOOT cleared: listed in `attack_unapplied`). Past the head -- the gate (ChooseWeapon, RELOAD/NOAMMO,
    /// CanAttackTarget, the TARGET/PURSUE push, func_005658D0, the no-shoot test, the cone) then the tail -- refused by
    /// name: that AI's AttackTick stops (sticky). Returns whether it fired; true makes SensorPreTick's Request1 here.
    pub(crate) fn attack_tick(&mut self, census: usize, mut i: AttackIn) -> Result<bool, String> {
        if let Some(e) = self.attack_refused.get(&census) {
            return Err(e.clone());
        }
        if i.body.is_none() {
            // (no body yet -- the followers are made after the first frames: not sticky, its draws missing)
            self.attack_nobody += 1;
            return Err("the AI's body (its kit) not made yet".into());
        }
        let r = (|| -> Result<bool, String> {
            let a = *self.attack.get(&census).ok_or("SEAL_AI_PARAMS' trigger (its making's draws not given)")?;
            let play = i.body.take().ok_or("the AI's body (its kit)")?;
            let kit = &mut play.player.body.kit;
            let sp = sim::aifire::spray(i.navy, a.spray, kit.cur_item_has_ammo(), i.dt);
            self.attack.get_mut(&census).unwrap().spray = sp.timer;
            if sp.fired {
                // (lane ai24) func_005659E0's effects: m_fire.m_spread 0, func_0060A2D0(m_67c, true) -- the own target's
                // wide count m_40 = m_44 --, SetCurFireMode(AUTOFIRE), SetTrigger(true, 0) (m_trigger_power 0: read by
                // nothing live); then AttackTick's WillFireWeapon, m_5c0 on a shot (not carried)
                self.attack_counts[0] += 1;
                self.attack.get_mut(&census).unwrap().fire.spread = 0.0;
                self.own.entry(census).or_default().n40 = None;
                kit.set_cur_fire_mode(3);
                kit.set_trigger(true);
                let cx = play.setup.ctx();
                let fired = play.player.ai_will_fire(&cx).map_err(|e| format!("the spray's WillFireWeapon: {e}"))?;
                if fired {
                    self.attack_counts_tail[2] += 1;
                    self.attack_unapplied.insert("AttackTick's shot: m_5c0 (the shot's time) not carried".into());
                }
                return Ok(fired);
            }
            let states = i.states.take().ok_or("the AI's state stack")?;
            let may = sim::aifire::may_attack(&states)?;
            let tg = self.own_tg(census);
            let hi = sim::aifire::HeadIn {
                may_attack: may,
                item: kit.cur().map(|w| w.id),
                team_40000: false,
                ws_one: false,
                target: tg.valid.then(|| (tg.held(), sim::target::time_since_last_sighting(i.clock, tg.time_lost_sight))),
                b: self.pool.attack_budget(),
            };
            let hd = sim::aifire::attack_head(&hi, 0);
            if std::env::var_os("N69").is_some() && census == std::env::var("N69C").ok().and_then(|v| v.parse().ok()).unwrap_or(2) {
                eprintln!("[n69] ck {} head {:?} hi may {} tgt {:?} b {:?} states {:?}", i.clock, hd, hi.may_attack, hi.target, hi.b, states);
            }
            match hd {
                sim::aifire::Head::LetGo(lg) => {
                    self.let_go(census, &mut i, play, lg.weapon_state)?;
                    self.attack_counts[1] += 1;
                    Ok(false)
                }
                sim::aifire::Head::Out => {
                    self.attack_counts[2] += 1;
                    Ok(false)
                }
                sim::aifire::Head::Gate => {
                    self.attack_counts[3] += 1;
                    self.attack_gate(census, &mut i, play, &states, tg, may)
                }
            }
        })();
        if let Err(e) = &r {
            self.attack_refused.insert(census, e.clone());
        }
        // (lane n48) SensorPreTick's Request1 on an AttackTick that answers true: a done request at the pool's front,
        // counted among the frame's six and never cast (cb-shoot-3: SEAL 6's spray from 1473 takes a slot every frame,
        // so the player's rays rotate over its three targets two a frame -- the record has no ray at SEAL 6 at 1482,
        // 1485, 1488)
        if r == Ok(true) {
            let me = self.seal_id(census);
            self.pool.request_done(me);
        }
        r
    }

    /// (lane n50) CSealCtrlAi::PreTick's dead arm (m_isAlive clear: the slices widened -- mzfree's --, func_005659E0,
    /// return true): no target look, no SensorPreTick, so no AttackTick. The spray kept up: run down, or -- with a timer
    /// and ammunition -- its trigger held on a dead body (SetTrigger(true): the kit fires): refused by name.
    pub(crate) fn dead_tick(&mut self, census: usize, navy: bool, body: Option<&mut crate::play::Play>, dt: f32) -> Result<(), String> {
        if let Some(e) = self.attack_refused.get(&census) {
            return Err(e.clone());
        }
        let Some(a) = self.attack.get_mut(&census) else { return Ok(()) };
        let r = (|| {
            let has = match body {
                Some(p) => p.player.body.kit.cur_item_has_ammo(),
                None if navy || !(a.spray > 0.0) => false,
                None => return Err("the dead AI's spray: its body (its kit) not made".to_string()),
            };
            let sp = sim::aifire::spray(navy, a.spray, has, dt);
            a.spray = sp.timer;
            if sp.fired {
                return Err("the dead AI's spray fires (func_005659E0's SetTrigger on a dead body: not modelled)".into());
            }
            Ok(())
        })();
        if let Err(e) = &r {
            self.attack_refused.insert(census, e.clone());
        }
        r
    }

    /// func_00565B80 (OVL2 0x565B80): the two trigger times rolled on the game's stream; on the body (no AI rides a
    /// turret here: func_0060F9A0 false) SetWeaponState(state) and func_0060FA90(0) -- SetAimPointW(NULL): the aim
    /// invalid, the goal -z --, SetTrigger(false), ClearGoal(GOAL_SHOOT) on the controller's carried goal.
    fn let_go(&mut self, census: usize, i: &mut AttackIn, play: &mut crate::play::Play, ws: u32) -> Result<(), String> {
        let mut t = self.attack[&census].tr;
        if std::env::var_os("N70").is_some() {
            eprintln!("[n70] {} let_go census {census} ws {ws}", client::particles::DT_FRAME.load(std::sync::atomic::Ordering::Relaxed));
        }
        struct G<'a>(&'a mut dyn FnMut() -> i32);
        impl sim::airand::Rand for G<'_> {
            fn rand(&mut self) -> i32 {
                (self.0)()
            }
        }
        t.roll(&mut G(&mut *i.rand));
        self.attack.get_mut(&census).unwrap().tr = t;
        play.player.ai_set_weapon_state(ws).map_err(|e| format!("func_00565B80's SetWeaponState({ws}): {e}"))?;
        body_aim(play, None).map_err(|e| format!("func_00565B80's func_0060FA90(0): {e}"))?;
        play.player.body.kit.set_trigger(false);
        // (lane ai20) ClearGoal(GOAL_SHOOT) on the controller's carried goal
        match i.goal.as_deref_mut() {
            Some(g) => sim::goal::clear_goal(g, 4),
            None => return Err("func_00565B80's ClearGoal(GOAL_SHOOT): the controller's goal not handed".into()),
        }
        Ok(())
    }

    /// (lane ai19) AttackTick past the head (seal_ai.cpp, OVL2 0x563E10), live: not in a turret (func_0060F9A0: no AI
    /// rides one here -- the vehicles' riders are not made); SetWeaponState(1) on the body (listed, not applied);
    /// ChooseWeapon's test -- the item empty, or `KitWeapon::ai_accuracy` at the target's range (CTarget::GetRange: the
    /// own target's vector's length -- m_distSq is vec.vec, examples/rangecheck 8/8 on ai17's records) under
    /// `data_00650270` -- refused by name (ChooseWeapon is not written); the magazine empty: the RELOAD / NOAMMO push
    /// refused (CAiSReload not live). Then the decision `sim::airand::gate` holds (469/469 + 244/244 Fire ticks of
    /// ai17-die-1 / ai17-shoot-1: the pushes as the record's Q lines, the 0.25 chance, func_005658D0, the aim's dot):
    /// CanAttackTarget under the hold-fire (m_aibit16/17: only the player's orders to his team write them,
    /// seal_command.cpp -- an enemy's are the constructor's 0; a Navy SEAL's refused), the push (TARGET or PURSUE:
    /// `sim::stack::can_push` over the live stack; one it allows is refused -- those states' Begin/Tick are not live;
    /// one refused goes on, as the record's SCRIPT tops do), the chance drawn on the game's stream, func_005658D0 (false:
    /// the trigger let go, the tick done -- the commonest path), the no-shoot test (the player's m_noshoot: the
    /// constructor's clear, no mission command here sets it), the callout block (decided where it cannot run; where it
    /// could, refused: m_770 has SensorPreTick's callout for a writer, not live) and SetGoalDir(4)'s cone (refused: the
    /// controller's goals are not carried live, and a goal of a higher kind refuses the direction).
    fn attack_gate(&mut self, census: usize, i: &mut AttackIn, play: &mut crate::play::Play, states: &[(i32, Option<u32>)], tg: sim::target::Tg, may: bool) -> Result<bool, String> {
        let k = i.k.ok_or("the gate's tunings (OVL2) not read")?;
        let ctl = i.ctl.ok_or("the AI's controller")?;
        // (lane ai21) SetWeaponState(1) on the body (not in a turret)
        play.player.ai_set_weapon_state(1).map_err(|e| format!("AttackTick's SetWeaponState(1): {e}"))?;
        let kit = &mut play.player.body.kit;
        let range = (tg.vec[0] * tg.vec[0] + tg.vec[1] * tg.vec[1] + tg.vec[2] * tg.vec[2]).sqrt();
        let w = kit.cur().ok_or("the item in hand")?;
        if !w.known {
            return Err(format!("item {} not in the weapon list (its m_ai_params)", w.id));
        }
        if !kit.cur_item_has_ammo() || w.ai_accuracy(range, false) < k.choose_below {
            // (lane aibody12) ChooseWeapon(hint): AttackTick's hint (the range, a burst) over the kit's items
            let mut items = Vec::with_capacity(kit.weapons.len());
            for (j, x) in kit.weapons.iter().enumerate() {
                items.push(match x {
                    Some(x) if !x.known => return Err(format!("ChooseWeapon: item {} not in the weapon list (its m_ai_params)", x.id)),
                    Some(x) => Some((x.id, x.max_fire_mode, x.ai_accuracy(range, false), kit.item_has_ammo(j))),
                    None => None,
                });
            }
            match sim::sreload::choose_weapon(&items) {
                Some(b) if b as i32 != kit.selected => {
                    // (lane aibody17) the change: SetCurItemByIndex(best) on the body's kit, func_00565D30, SetTrigger(false)
                    ai_change_item(play, b)?;
                    self.d30(census, play, tg, &mut *i.rand, i.navy).map_err(|e| format!("ChooseWeapon's {e}"))?;
                    play.player.body.kit.set_trigger(false);
                    self.choose_counts[0] += 1;
                    self.choose_counts[2] += 1;
                }
                Some(_) => {
                    kit.set_trigger(false);
                    self.choose_counts[0] += 1;
                }
                None => self.choose_counts[1] += 1,
            }
        }
        let kit = &mut play.player.body.kit;
        // CurMagHasAmmo (an AI's infinite ammunition: none -- the cheat is the player's)
        if !kit.cur_mag_has_ammo(false) {
            if !kit.cur_item_has_ammo() {
                return Err(if i.navy {
                    "the item empty on a Navy SEAL: SetItemAmmo(item, 0, 30, 1) not written".into()
                } else {
                    "the item empty: the NOAMMO push (CAiSNoAmmo: func_006082E0's search of the mission's ammunition pickups -- not here)".into()
                });
            }
            // (lane aibody12) PushAiState(AI_STATE_RELOAD, 0) once CanPushAiState allows it, SetActive(true) -- the push
            // on the controller after this pass (`Free::reload_push`); its two own-stack signals let the trigger go
            let st = ctl.stack.as_ref().ok_or("the AI's state stack")?;
            let held = ctl.script.as_ref().is_some_and(|s| s.f.w.hold) && st.kinds.contains(&1);
            let pi = sim::stack::PushIn {
                bits: (ctl.asleep as u32) << 8 | (ctl.snoozing as u32) << 9,
                alive: true,
                m14: (may as u32) << 1 | (held as u32) << 2,
                stun: false,
                script: ctl.script.as_ref().map(|s| (s.f.w.hold, s.f.w.mode, s.f.w.m60, ctl.aware.band() as i32)),
                own_rec: None,
            };
            let top = st.top();
            if sim::stack::can_push(sim::stack::RELOAD, 0, st, &pi, || sim::stack::own_can_push(top, sim::stack::RELOAD, pi.script))? {
                kit.set_trigger(false);
                kit.set_trigger(false);
                self.reload_pushes.push(census);
            }
            // func_00565B80(ws): an enemy's ws 2 (m_4c & 0x20, the unit's m_a4, m_aibit11 not set on an enemy)
            self.let_go(census, i, play, 2)?;
            return Ok(false);
        }
        // (lane aibody16) a Navy SEAL's hold-fire: m_aibit16 set, 17 clear -- InitAiBrain's, CreateSinglePlayerUnits'
        // order 6 and the default fireteam_command 4 (every SP mission's); the player's orders that rewrite them are not
        // run here (see `set_target_flags`); SetTarget's own clear of bit 17 leaves it clear. An enemy's: both 0.
        let bits = if i.navy { 2 | 1u32 << 16 } else { 0 };
        let st = ctl.stack.as_ref().ok_or("the AI's state stack")?;
        let top = st.top();
        let script = ctl.script.as_ref().map(|s| (s.f.w.mode, s.f.w.m60, ctl.aware.band() as i32));
        let p = sim::ai::Group { state: top, bits, aware: [ctl.aware.decay.value, 0.0], ..Default::default() };
        let ai = sim::airand::AttackIn { dt: i.dt, b: true, ss: 2, navy: i.navy, clock: i.clock, tg, ..Default::default() };
        let kinds: Vec<i32> = states.iter().map(|s| s.0).collect();
        let gi = sim::airand::GateIn { p: &p, stack: &kinds, script, region6: {
            let maps = i.maps.ok_or("the AI maps")?;
            let pos = self.ins.get(census).ok_or("the AI not in the list")?.pos;
            let l = maps.location(pos).ok_or("the AI's map cell (m_mapLocValid) off the maps: its last not carried")?;
            maps.maps().any(|m| m.regions.iter().any(|r| r.kind == 6 && r.contains(l)))
        } };
        // the gate's decision up to the dot (the dot itself refused below)
        let g = sim::airand::gate(&k, &ai, &gi, Default::default())?;
        if g.push != sim::airand::Push::None {
            let target = match g.push {
                sim::airand::Push::Target => true,
                _ => sim::airand::chance(k.target_chance, &mut G(&mut *i.rand)),
            };
            let kind = if target { 26 } else { 12 };
            let held = ctl.script.as_ref().is_some_and(|s| s.f.w.hold) && kinds.contains(&1);
            let pi = sim::stack::PushIn {
                bits: (ctl.asleep as u32) << 8 | (ctl.snoozing as u32) << 9,
                alive: true,
                m14: (may as u32) << 1 | (held as u32) << 2,
                stun: false,
                script: ctl.script.as_ref().map(|s| (s.f.w.hold, s.f.w.mode, s.f.w.m60, ctl.aware.band() as i32)),
                own_rec: None,
            };
            if sim::stack::can_push(kind, 0, st, &pi, || sim::stack::own_can_push(top, kind, pi.script))? {
                // (lane ai22) PushAiState(TARGET, 0) / (lane ai24) PushAiState(PURSUE, 0): the push's own words on the
                // controller after this pass (`Free::target_push` / `Free::pursue_push`); here the two signals'
                // ClearGoal(GOAL_NONE) (SIGNAL_2 to the top, SIGNAL_0 to the new state) on the goal the cone writes next
                let g = i.goal.as_deref_mut().ok_or("the TARGET / PURSUE push's ClearGoal: the controller's goal not handed")?;
                sim::goal::clear_goal(g, 0);
                self.target_pushes.push((census, target));
                self.attack_counts_gate_push += 1;
            }
        }
        if std::env::var_os("N69").is_some() && census == std::env::var("N69C").ok().and_then(|v| v.parse().ok()).unwrap_or(2) {
            eprintln!("[n69] ck {} gate fire {} push {:?} tr {} {}", i.clock, g.fire, g.push, self.attack.get(&census).map_or(0.0, |a| a.tr.m744), self.attack.get(&census).map_or(0.0, |a| a.tr.m748));
        }
        if !g.fire {
            play.player.body.kit.set_trigger(false);
            self.attack_counts_gate[0] += 1;
            return Ok(false);
        }
        // the no-shoot test: the player's m_noshoot clear
        // (lane ai26) the grenade callout's block (`sim::airand::callout`, held by airand_record's callout chain): m_5c8 at
        // 3 or more and the clock past m_770 by more than data_0064FF80 -- then Chance(data_00650278 * training) (no
        // draw when data_0066B218 is set: a bss byte nothing in the decomp writes, 0 in every record's co group) and
        // m_770 the clock; func_00565110 (the grenade's choice and throw) when the chance comes up: refused
        let m770 = self.attack.get(&census).map(|a| a.m770).ok_or("the callout: the AI's m_770")?;
        let training = ctl.ai_params.map(|p| p.training);
        let co = sim::airand::Callout { m5c8: ctl.aware.m_5c8, m770, training: training.unwrap_or(0.0), forced: false };
        if let Some(c) = sim::airand::callout(&k, &ai, &co) {
            if let Some(p) = c {
                let t = training.ok_or("the callout's chance: m_aiParams.training (InitAiBrain's merge) not read")?;
                if sim::airand::chance(k.callout_chance * t, &mut G(&mut *i.rand)) {
                    let gk = i.grenade.ok_or("func_00565110: the grenade table (OVL2) not read")?;
                    self.grenade_choice(census, &gk, k.grenade_wait, i.clock, m770, Some(top), i.hit, &play.player.body.kit)?;
                }
                let _ = p;
            }
            self.attack.get_mut(&census).unwrap().m770 = i.clock;
            self.attack_counts_callout[0] += 1;
        }
        // (lane ai20) SetGoalDir(4, the own target's m_pos): refused (dot 1) under a goal of a higher kind --
        // `Ctl::goal_above4`, held by goalkind_record -- else the facing's dot with the flattened direction; under the
        // cone (LerpW(data_00650288, data_00650280, data_00650290)) the trigger let go
        let above = ctl.goal_above4()?;
        let face = i.face.ok_or("SetGoalDir(4): the AI's facing (its node: the body not posed)")?;
        let g = i.goal.as_deref_mut().ok_or("SetGoalDir(4): the controller's goal not handed")?;
        let dot = if above { 1.0 } else { sim::goal::set_goal_dir(g, 4, Some(tg.vec), false, face) };
        self.attack_counts_gate[1] += 1;
        if std::env::var_os("N69").is_some() && census == std::env::var("N69C").ok().and_then(|v| v.parse().ok()).unwrap_or(2) {
            eprintln!("[n69] ck {} cone dot {} cone {} above {}", i.clock, dot, k.cone, above);
        }
        if dot < k.cone {
            play.player.body.kit.set_trigger(false);
            self.attack_counts_gate[2] += 1;
            return Ok(false);
        }
        self.attack_counts_gate[3] += 1;
        self.attack_tail_live(census, i, play, tg)
    }

    /// (lane ai20) AttackTick's tail live (`sim::aifire::attack_tail`, held by aiattack_record / aifire_record): `m_fire`
    /// carried per AI ([`Attack::fire`]) with the trigger words, func_0055F3B0's setup on the own target's
    /// GetTargetPosW and m_velW, the item and its fire mode; func_0055F0A0 (when the timer had passed m_748) from the
    /// AI's own GetTargetPosW and m_velW with the item's muzzle velocity and its spread (the weapon's AI accuracy at
    /// the straight shot's distance, the difficulty row, the target down, GetAccuracyFactor: m_aiParams.accuracy, the
    /// AI's stance and m_velW, m_dicipline's 1 -- refused once it may have moved); FireWhenReady refused by name (SetAimPointW on the AI
    /// body, func_005DEE90, SetWeaponState(1)'s weapon state, CanFire); a held aim (0x4000000) past 3 s rolled on the
    /// game's stream; the trigger let go and the aim dropped when the aim is not ok; the timer run out:
    /// func_00565D30 refused; WillFireWeapon with the trigger up (0 or 3: the burst count cleared, no shot), with it
    /// down refused (the weapon-up Weight and CanFire on the AI body).
    /// func_00565D30 (seal_ai.cpp, OVL2 0x565D30: `sim::airand::d30_case`, held by airand_record's Aw lines) then the two
    /// rolled -- the timer's end in AttackTick's tail and ChooseWeapon's change of item. Its inputs: the item's GetIDType and
    /// m_maxfiremode, its m_ai_params' ends (GetWeaponEffectiveRange), func_0060A850 on the own target and its GetRange
    /// (sqrtf(m_distSq): the cache at m_dist, when set, holds that same root -- Update clears bit 0 whenever the vector
    /// changes), m_navyseal. m_6c0 (the count it sets: data_006501F0 / F8) has no reader in the decomp: listed, not carried.
    fn d30(&mut self, census: usize, play: &mut crate::play::Play, tg: sim::target::Tg, rand: &mut dyn FnMut() -> i32, navy: bool) -> Result<(), String> {
        let kit = &mut play.player.body.kit;
        let w = kit.cur().ok_or("func_00565D30: the item in hand")?;
        let mode = kit.fire_modes.get(kit.selected.max(0) as usize).copied().ok_or("func_00565D30: the item's fire mode")?;
        let dist_sq = tg.vec[0] * tg.vec[0] + tg.vec[1] * tg.vec[1] + tg.vec[2] * tg.vec[2];
        let c = sim::airand::D30Case {
            id: w.id_type as i32,
            max_mode: w.max_fire_mode,
            mode0: mode,
            min_range: w.ai_range.0,
            max_range: w.ai_range.1,
            valid: tg.valid,
            dist_sq,
            dist: dist_sq.sqrt(),
            tflags: 0,
            navy,
        };
        let mut tr = self.attack.get(&census).ok_or("func_00565D30: the AI's trigger words (m_734..m_748) not made")?.tr;
        let choice = sim::airand::d30_case(&c, Default::default());
        let new_mode = match choice {
            sim::airand::D30Choice::None => None,
            sim::airand::D30Choice::Fixed([a, b, c2, d], m) => {
                tr.set_times(a, b, c2, d, &mut G(&mut *rand));
                Some(m)
            }
            sim::airand::D30Choice::Chance([a, b, c2, d]) => {
                let burst = sim::airand::chance(0.5, &mut G(&mut *rand));
                tr.set_times(a, b, c2, d, &mut G(&mut *rand));
                Some(if burst { sim::airand::BURST } else { sim::airand::AUTOFIRE })
            }
        };
        if let Some(m) = new_mode {
            kit.set_cur_fire_mode(m);
        }
        // m_6c0 is the own target's m_44 (0x67C + 0x44): ModifyAimDir's wide-shot count, copied to m_40 at each sighting
        // (cb-shoot-5's Navy shots: n44 0). Control N50_N44_CTOR=1 (delete at merge): the constructor's count for all
        if c.valid && std::env::var_os("N50_N44_CTOR").is_none() {
            let n = if navy {
                0
            } else if c.id == 101 && c.max_mode < sim::airand::BURST {
                2
            } else {
                4
            };
            self.own.entry(census).or_default().n44 = Some(n);
        }
        tr.roll(&mut G(&mut *rand));
        self.attack.get_mut(&census).unwrap().tr = tr;
        if std::env::var_os("AI26_TRACE").is_some() {
            eprintln!("[ai26] {census} func_00565D30: {choice:?} mode {new_mode:?} -> m_744 {} m_748 {}", tr.m744, tr.m748);
        }
        Ok(())
    }

    /// (lane aibody16/18) A Navy SEAL's SetTarget ChooseWeapon(CAiWepHint(range), m_mode 1) on its body's kit
    /// ([`sim::sreload::choose_weapon_hint`]): in hand, SetTrigger(false); none, nothing; another item -- (lane aibody18)
    /// the change as AttackTick's (`ai_change_item`: SetCurItemByIndex), func_00565D30 on the own target as SetTarget
    /// just left it (its draws on `rand`, the pass's stream at the SetTarget: the caller runs this right after the
    /// ShareTarget that queued it), then SetTrigger(false).
    pub(crate) fn navy_choose_run(&mut self, census: usize, range: f32, play: &mut crate::play::Play, rand: &mut dyn FnMut() -> i32) -> Result<(), String> {
        let kit = &mut play.player.body.kit;
        let mut items = Vec::with_capacity(kit.weapons.len());
        for (n, w) in kit.weapons.iter().enumerate() {
            items.push(match w {
                Some(w) if !w.known => return Err(format!("ChooseWeapon: item {} not in the weapon list (its m_ai_params)", w.id)),
                Some(w) => Some((w.id, w.max_fire_mode, w.ai_accuracy(range, false), kit.item_has_ammo(n), w.sound_radius)),
                None => None,
            });
        }
        match sim::sreload::choose_weapon_hint(&items, 1) {
            Some(b) if b as i32 != kit.selected => {
                ai_change_item(play, b)?;
                let tg = self.own_tg(census);
                self.d30(census, play, tg, rand, true).map_err(|e| format!("ChooseWeapon's {e}"))?;
                play.player.body.kit.set_trigger(false);
                self.choose_counts[0] += 1;
                self.choose_counts[2] += 1;
            }
            Some(_) => {
                kit.set_trigger(false);
                self.choose_counts[0] += 1;
            }
            None => self.choose_counts[1] += 1,
        }
        Ok(())
    }

    fn attack_tail_live(&mut self, census: usize, i: &mut AttackIn, play: &mut crate::play::Play, tg: sim::target::Tg) -> Result<bool, String> {
        let kit = &play.player.body.kit;
        let tc = self.census_of(tg.ent).ok_or("the tail: the own target a turret (its GetTargetPosW)")?;
        let spot = i.spot.as_mut().ok_or("the tail: the bodies' spots not handed")?;
        let (tp, tv, tstate) = spot(tc).map_err(|e| format!("the tail: the target's GetTargetPosW / m_velW: {e}"))?;
        let (from, fv, stance) = spot(census).map_err(|e| format!("the tail: the AI's GetTargetPosW / m_velW: {e}"))?;
        let w = kit.cur().ok_or("the tail: the item in hand")?;
        let mode = kit.fire_modes.get(kit.selected.max(0) as usize).copied().ok_or("the tail: the item's fire mode")?;
        let muzzle = i.muzzle.and_then(|m| m(w.id)).ok_or("the tail: the item's muzzle velocity (ZWEAPON)")?;
        let a = self.attack.get_mut(&census).ok_or("the tail: the AI's trigger words")?;
        let (mut fire, mut tr) = (a.fire, a.tr);
        let m70c_now = a.dicipline.value;
        // func_0055F0A0's spread at the distance its straight shot will find (the same setup and shot on a copy: m_dist
        // is the straight shot's); AI state 4 (DEPLOY on top) takes accuracy 1; the target down (its m_state 2) halves
        // the row's figure; the factor GetAccuracyFactor's (m_d4, the stance, moving past 25, m_70c)
        let spread = {
            let mut q = fire;
            let ok = q.flags & 0x4000000 == 0
                && sim::aifire::setup(&mut q, w.id, mode, tp, tv, 6)
                && q.flags & 0xE0000 == 0
                && sim::aifire::straight(&mut q, from, fv, muzzle).is_ok();
            if ok {
                let deploy = i.states.as_ref().and_then(|s| s.first()).is_some_and(|s| s.0 == 4);
                let (d4, _) = i.acc.clone().map_err(|e| format!("the tail's spread: GetAccuracyFactor -- {e}"))?;
                let m70c = m70c_now;
                Some(sim::aifire::SpreadIn {
                    weapon_acc: if deploy { 1.0 } else { w.ai_accuracy(q.dist, false) },
                    row: i.row0.ok_or("the tail's spread: data_0064FE60 (the difficulty table) not read")?,
                    // (lane n50) func_0055F0A0's Navy figure 1.5 for the row's (cb-shoot-5's bravo1: acc 1, no noise) --
                    // control N50_SPREAD_NAVY0=1 (delete at merge): the row for all
                    navy: i.navy && std::env::var_os("N50_SPREAD_NAVY0").is_none(),
                    target_down: tstate == 2,
                    acc_factor: sim::aifire::accuracy_factor(d4, stance as u8, fv, m70c),
                })
            } else {
                None
            }
        };
        // (lane ai21) ai::CheckLineOfFire's list: the shooter's target list in its order (the entries' entities as they
        // stand: alive, on its side, m_posW)
        let me = self.seal_id(census);
        let my_team = self.ins.get(census).map_or(0, |s| s.team);
        let lof: Option<Vec<sim::aifire::LofEntry>> = self.last.as_ref().and_then(|m| m.get(&me)).map(|l| {
            l.iter()
                .filter(|t| t.id != 0)
                .map(|t| {
                    let s = self.census_of(t.id).and_then(|c| self.ins.get(c));
                    sim::aifire::LofEntry {
                        is_target: t.id == tg.ent,
                        alive: s.is_some_and(|s| s.alive),
                        friend: s.is_some_and(|s| s.team & my_team != 0),
                        pos: s.map_or([0.0; 3], |s| s.pos),
                    }
                })
                .collect()
        });
        let shooter = self.ins.get(census).map(|s| s.pos).ok_or("the tail: the AI not in the list")?;
        let target_pos = tg.valid.then_some(tg.pos);
        let ti = sim::aifire::TailIn { dt: i.dt, target_pos: tp, target_vel: tv, item: w.id, fire_mode: mode, from, from_vel: fv, muzzle, spread };
        let rand = &mut *i.rand;
        let mut roll = |t: &mut sim::airand::Trigger| t.roll(&mut G(&mut *rand));
        let dt = i.dt;
        let mut said: Option<String> = None;
        // FireWhenReady (seal_ai.cpp, OVL2 0x563BD0) on the body: each callee asked where the game asks it -- the facing
        // under 0x2000000 (SetLookDirW(AIL_11): refused), CanFire(true, true), CheckLineOfFire under 0x800000,
        // func_0060FA90 under 0x400000 (0x100000's func_0060F9F0 refused), SetWeaponState(1) and func_0060F9B0 under
        // 0x1000000 -- then `sim::aifire::fire_when_ready` over those answers (held by aiattack_record / aiaim_record)
        let mut ready = |p: &mut sim::aifire::FireParams| -> Result<bool, &'static str> {
            let r = (|| -> Result<bool, String> {
                if p.flags & 0x2000000 != 0 {
                    return Err("FireWhenReady's facing (flag 0x2000000: item 11): SetLookDirW(AIL_11) not live".into());
                }
                let cx = play.setup.ctx();
                let cf = play.player.ai_can_fire(&cx).map_err(|e| format!("FireWhenReady's CanFire: {e}"))?;
                let lf = if cf && p.flags & 0x800000 != 0 {
                    let l = lof.as_ref().ok_or("ai::CheckLineOfFire: the shooter's target list not held")?;
                    sim::aifire::check_line_of_fire(target_pos, shooter, l, 8.0)
                } else {
                    true
                };
                let mut ri = sim::aifire::ReadyIn { facing_dot: 1.0, can_fire: cf, line_of_fire: lf, aim_set: false, aim_dot: 0.0, weapon_state: 0 };
                if cf && (p.flags & 0x800000 == 0 || lf) {
                    if p.flags & 0x100000 != 0 {
                        return Err("FireWhenReady's aim in the SEAL's frame (flag 0x100000: func_0060F9F0) not live".into());
                    }
                    if p.flags & 0x400000 != 0 {
                        ri.aim_set = body_aim(play, Some(p.aim_point_w)).map_err(|e| format!("FireWhenReady's func_0060FA90: {e}"))?;
                        if ri.aim_set && p.flags & 0x1000000 != 0 {
                            play.player.ai_set_weapon_state(1).map_err(|e| format!("FireWhenReady's SetWeaponState(1): {e}"))?;
                            ri.aim_dot = play.player.aim.dot();
                            ri.weapon_state = play.player.weapon_state().ok_or("FireWhenReady: the body's weapon-up not made")?;
                        }
                    }
                }
                Ok(sim::aifire::fire_when_ready(p, &ri, dt))
            })();
            r.map_err(|e| {
                said = Some(e);
                "FireWhenReady refused"
            })
        };
        let o = match sim::aifire::attack_tail(&mut fire, &mut tr, &ti, &mut roll, &mut ready) {
            Ok(o) => o,
            Err(e) => return Err(said.take().unwrap_or_else(|| e.to_string())),
        };
        if std::env::var_os("N69").is_some() && census == std::env::var("N69C").ok().and_then(|v| v.parse().ok()).unwrap_or(2) {
            eprintln!("[n69] ck {} tail {:?} fl {:x} to {} tr {} {}", i.clock, o, fire.flags, fire.timeout, tr.m744, tr.m748);
        }
        let a = self.attack.get_mut(&census).unwrap();
        a.fire = fire;
        a.tr = tr;
        play.player.body.kit.set_trigger(o.trigger);
        self.attack_counts_tail[0] += 1;
        if o.ready == Some(true) {
            self.attack_counts_tail[1] += 1;
        }
        if o.timer_out {
            // (lane ai26) func_00565D30 then the two rolled ([`Live::d30`])
            self.d30(census, play, tg, &mut *i.rand, i.navy)?;
            self.attack_counts_callout[2] += 1;
        }
        // WillFireWeapon (AttackTick's return): the body's kit with its weapon-up's Weight and CanFire
        let cx = play.setup.ctx();
        let fired = play.player.ai_will_fire(&cx).map_err(|e| format!("AttackTick's WillFireWeapon: {e}"))?;
        if fired {
            // PlayAiSound(66) under Bit16OnlyT (an enemy's m_aibit16/17: 0 -- none); m_dicipline multiplied, m_5c0.
            // (lane n50) a Navy SEAL's bits are 16 set, 17 clear (above): its shot's 66 -- the gap data_0066AE80[66] 0,
            // chance 1 (no draw), PlayAt from no point -- queued for the voice queue's tick (cb-shoot-5's bravo1 at 1576:
            // the PostTick's PickSound). Control N50_NO_SHOT66=1 (delete at merge)
            if i.navy && std::env::var_os("N50_NO_SHOT66").is_none() && client::vocal::ai_sound_gap(66, i.clock) {
                client::vocal::ai_sound_stamp(66, i.clock);
                client::vocal::play_at(census, 66, None);
            }
            let k = i.k.ok_or("the shot's m_dicipline: the gate's tunings (OVL2) not read")?;
            self.attack.get_mut(&census).unwrap().dicipline.value *= k.dicipline_shot;
            self.attack_counts_tail[2] += 1;
            self.attack_unapplied.insert("AttackTick's shot: m_5c0 (the shot's time) not carried".into());
        }
        Ok(fired)
    }

    /// (lane ai26) CSealCtrlAi::SensorPreTick's callout after AttackTick (seal_sensors.cpp; `sim::airand::sensor_callout`,
    /// held by airand_record's callout chain: m_770 at each At line's entry): on the own target as AttackTick left it,
    /// m_770 and m_aiParams.training -- SensorChance(data_006509F8 * training) from the game's rand (no draw when
    /// data_0066B7C8 is set: a bss byte nothing in the decomp writes, 0 in every record), func_00565110 when it comes up
    /// refused (that AI's AttackTick stops), m_770 the clock. Runs for an AI whose AttackTick stopped too (the game's
    /// SensorPreTick does).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sense_callout(&mut self, census: usize, navy: bool, clock: f32, training: Option<f32>, k: &sim::airand::SensorConsts, rand: &mut dyn FnMut() -> i32, gk: Option<&sim::airand::GrenadeConsts>, kit: Option<&sim::kit::Kit>, top: Option<i32>, hit: Option<bool>) -> Result<(), String> {
        let Some(m770) = self.attack.get(&census).map(|a| a.m770) else { return Ok(()) };
        let tg = self.own_tg(census);
        let Some(c) = sim::airand::sensor_callout(k, navy, clock, m770, training.unwrap_or(0.0), false, &tg) else { return Ok(()) };
        if c.is_some() {
            let t = training.ok_or("SensorPreTick's callout: m_aiParams.training (InitAiBrain's merge) not read")?;
            if sim::airand::chance(k.callout_chance * t, &mut G(rand)) {
                let r = match (gk, kit) {
                    (Some(gk), Some(kit)) => self.grenade_choice(census, gk, k.grenade_wait, clock, m770, top, hit, kit),
                    _ => Err("func_00565110: the grenade table (OVL2) or the AI's kit not to hand".to_string()),
                };
                if let Err(e) = r {
                    let e = format!("SensorPreTick's callout: {e}");
                    self.attack_refused.entry(census).or_insert_with(|| e.clone());
                    return Err(e);
                }
            }
        }
        self.attack.get_mut(&census).unwrap().m770 = clock;
        self.attack_counts_callout[1] += 1;
        Ok(())
    }

    /// (lane ai26) func_00565110(ai, EQUIP_NONE, own target, 0) ([`sim::airand::grenade_choice`]) for the AI at `census`:
    /// m_40c InitAiBrain's 0 until a round hits it (OnWeaponHit: refused then), the own target's team and m_distSq,
    /// the player's m_noshoot the constructor's clear, HasGrenadeRounds on the AI's kit.
    #[allow(clippy::too_many_arguments)]
    fn grenade_choice(&self, census: usize, gk: &sim::airand::GrenadeConsts, wait: f32, clock: f32, m770: f32, top: Option<i32>, hit: Option<bool>, kit: &sim::kit::Kit) -> Result<bool, String> {
        match hit {
            None => return Err("func_00572190: m_40c (OnWeaponHit's) -- the rounds' hits not known".into()),
            Some(true) => return Err("func_00572190: m_40c -- the AI was hit by a round (OnWeaponHit's time not carried)".into()),
            Some(false) => {}
        }
        let tg = self.own_tg(census);
        let me = self.ins.get(census).ok_or("func_00565110: the AI not in the list")?;
        let t = self.census_of(tg.ent).and_then(|c| self.ins.get(c)).ok_or("func_00565110: the own target's entity")?;
        let navy = me.team & 2 != 0;
        let dist_sq = tg.vec[0] * tg.vec[0] + tg.vec[1] * tg.vec[1] + tg.vec[2] * tg.vec[2];
        let r = sim::airand::grenade_choice(gk, wait, clock, m770, 0.0, top, navy, t.team & me.team != 0, false, dist_sq, &|item| u8::try_from(item).is_ok_and(|id| kit.has_rounds(id, 1)));
        if std::env::var_os("AI26_TRACE").is_some() {
            eprintln!("[ai26] {census} func_00565110 at {clock}: d^2 {dist_sq} -> {r:?}");
        }
        r
    }

    /// func_0060A850 on an entity id: an entity, alive, and an AI's not asleep (m_aibit8/9: the controller's asleep).
    /// (lane ai22) CSealCtrlAi::Tick's DecayTick(&m_dicipline, navy ? data_00650040 : data_00650038, dT) for an AI whose
    /// Tick runs this frame (awake, its controller not refused): nothing else reads it before the next AttackTick.
    pub(crate) fn dicipline_tick(&mut self, census: usize, navy: bool, k: &sim::airand::GateConsts, dt: f32) {
        if let Some(a) = self.attack.get_mut(&census) {
            a.dicipline.tick(k.dicipline_rate[navy as usize], dt);
        }
    }

    pub(crate) fn valid(&self, ent: u32) -> bool {
        ent != 0 && self.census_of(ent).and_then(|c| self.ins.get(c)).is_some_and(|s| s.alive && !s.asleep)
    }

    /// The own target as a line's `tg` group (the react test's and `current`'s reads).
    /// (lane ai28) func_0060A5B0 on the AI's own target: m_last_pos from its entity's place (no entity: nothing).
    pub(crate) fn update_last_pos(&mut self, census: usize) {
        let Some(o) = self.own.get(&census) else { return };
        let ent = o.t.ent;
        if ent == 0 {
            return;
        }
        if let Some(pos) = self.census_of(ent).and_then(|c| self.ins.get(c)).map(|s| s.pos)
            && let Some(o) = self.own.get_mut(&census)
        {
            o.t.last_pos = pos;
        }
    }

    pub(crate) fn own_tg(&self, census: usize) -> sim::target::Tg {
        let o = self.own.get(&census).copied().unwrap_or_default();
        let t = o.t;
        let pos = self.census_of(t.ent).and_then(|c| self.ins.get(c)).map_or([0.0; 3], |s| s.pos);
        sim::target::Tg {
            valid: self.valid(t.ent),
            ent: t.ent,
            alive: self.census_of(t.ent).and_then(|c| self.ins.get(c)).is_some_and(|s| s.alive),
            flags: t.flags,
            time_lost_sight: t.tls,
            time_visible: t.tvis,
            last_pos: t.last_pos,
            vec: t.vec,
            pos,
        }
    }

    /// (lane aibody4) CSealCtrlAi::OnSetTargetVisible(target `j`, `visible`, fresh: no ray) APPLIED: the slot's flags and
    /// sighting time ([`sim::seen::on_visible`]); the react test's SensorChance(0.25) drawn from the game's rand; SetAiAware
    /// through [`sim::aware::Aware::set_band`]; the own target's OnSetVisible and func_0060A6A0 (copy, aim bit). Not
    /// applied, listed in [`Live::unapplied`]: func_00605770's sound 70 and standing order anim, EnemyCallout's sighting
    /// sound, IncrTimesSeen, sound 64. EnemyCallout applied (lane aibody8: [`Live::enemy_callout`] -- the squad's ShareTarget, the
    /// voice event).
    /// Refused (Err): the 0x400 mark's reads not known, the lost event (SetAiEvent(2, Rfloat(1, 3)): the AI's event,
    /// HandleEvent's -- not live), or EnemyCallout's refusals.
    pub(crate) fn react(&mut self, census: usize, j: usize, visible: bool, fresh: bool, d: f32, side: &mut Side) -> Result<(), String> {
        let tid = self.seal_id(j);
        let sl = self.slots.get(&(census, j)).copied().unwrap_or_default();
        let tg = self.own_tg(census);
        let r = sim::airand::ReactIn { ent: tid, visible, flags: sl.flags, dist_sq: d, aware: side.aware.band() as i32, navy: side.navy, clock: side.clock, tg };
        // the 0x400 mark's reads: a first sighting of a SEAL not already marked -- near, its AI's RUSH state; far, its
        // weapon state
        let (mut rushing, mut weapon_state) = (false, 0);
        if visible && sl.flags & 0x600 == 0 {
            let (r, w) = (side.kit)(j).map_err(|e| format!("the 0x400 mark on census {j}: {e}"))?;
            rushing = r;
            weapon_state = w;
        }
        let s = sim::seen::SeenIn {
            fresh,
            friendly: false,
            seal: true,
            rushing,
            weapon_state,
            unk20: sl.unk20,
            target_delay: side.target_delay.ok_or("m_aiParams.target_delay (InitAiBrain's) not read")?,
            current: tg.ent != 0 && tg.ent == tid,
            sound64: false,
            aim_bit: Some(self.own.get(&census).is_some_and(|o| o.aim.bit())),
        };
        let mut drew = None;
        let o = sim::seen::on_visible(&r, &s, || {
            let c = (side.chance)(0.25);
            drew = Some(c);
            c
        });
        if o.lost_event {
            // (lane aibody8) SetAiEvent(2, Rfloat(1, 3), &target's m_posW): the own event written in place (kind, the
            // duration drawn from the game's rand, the place) -- the next hearing frame's EventTick ages it
            let x = (side.draw)().ok_or("SetAiEvent's Rfloat(1, 3): the game's rand stream not carried")?;
            let dur = 1.0 + 2.0 * (4.656_613e-10f32 * x as f32);
            let pos = (side.body)(j).ok_or("SetAiEvent: the lost target's m_posW (its body not posed)")?.0;
            self.ai_events.push((census, sim::aievent::AIE_POINT, dur, pos));
        }
        let note = |u: &mut std::collections::BTreeMap<usize, std::collections::BTreeSet<String>>, w: &str| {
            u.entry(census).or_default().insert(w.to_string());
        };
        if matches!(o.react, Some(sim::airand::React::Callout)) || drew == Some(true) {
            // (lane n48) func_00605770(this, true, 70, 1.0): PlayAiSound(70) (the gap 0, Chance 1 draws nothing) -- PlayAt
            // queues the voice (`client::vocal`: from no point for a Navy SEAL, else at m_posW); then standing
            // (GetStance(true)) func_00571010(ai, func_00609530(0), 2, stateStand) -- the pick's draw here, at the call, the
            // band GetAiAware's before this sighting's SetAiAware
            let at = if side.navy { None } else { Some((side.body)(census).ok_or("func_00605770's PlayAiSound: the AI's m_posW (its body not posed)")?.0) };
            client::vocal::play_at(census, 70, at);
            let st = side.own_stance.clone().ok_or("func_00605770's GetStance(true): the AI's body not made")?;
            if st.map_err(|e| format!("func_00605770's GetStance(true): {e}"))? == 0 {
                // (lane n50) the sightings (CollidePlayers' rays' answers, OnSetTargetVisible) are each AI's PrePostTick's,
                // after EVERY AI's Tick -- the pick's draw comes after the AIs' ScanTick draws (corpseC 1433: SEAL 6's
                // ScanTick draw 82f7fb4, then its pick 820f299; ours took the pick first: anim 350 for 352). It is taken
                // where the caller pushes the order, after the AI's body Tick. Control N50_NO_LATE_PICK=1: drawn here
                let d = if std::env::var_os("N50_NO_LATE_PICK").is_some() {
                    Some((side.draw)().ok_or("func_00609530(0)'s draw: the game's rand stream not carried")?)
                } else {
                    None
                };
                let band = side.aware.band() as i32;
                if band <= 2 {
                    self.orders.push((census, d, band));
                }
            }
        }
        if std::env::var_os("N65V").is_some() { eprintln!("[n65r] {} react census {census} j {j} vis {visible} fresh {fresh} d {d} flags {:x} callout {:?} react {:?} clock {} navy {}", client::particles::DT_FRAME.load(std::sync::atomic::Ordering::Relaxed), sl.flags, o.callout, o.react, side.clock, side.navy); }
        if o.callout.is_some() {
            // EnemyCallout(target, player or 0) (lane aibody8: applied) -- the squad's m_UnitsSeenBy bit; the first for the
            // squad tells it (Notify(0): ShareTarget over its SEALs) and plays the sighting's sound with its voice event
            let fl = if fresh { sl.flags | 2 } else { sl.flags & !2 };
            self.enemy_callout(census, j, fl, side)?;
        }
        if o.times_seen {
            note(&mut self.unapplied, "IncrTimesSeen (the target's stats)");
        }
        if o.flags & 0x400 != 0 && sl.flags & 0x400 == 0 && !rushing {
            note(&mut self.unapplied, "sound 64 (Bit16 && NotBit17 not read)");
        }
        // m_event.Initalize(): the AI's own event made new (kind AIE_UNKNOWN, duration 0, the place zero) -- put in place
        // before the next hearing frame's EventTicks, as SetAiEvent's. (lane n50) Was "no change": the hearing came later,
        // and an own event taken before the sighting outlived it -- cb-shoot-5's able2 kept bravo1's callout (AIE_POINT,
        // 1.5 s, heard at 1571) through its pursuit and looked at it at 1585 (SetLookPosW(5), two draws the record has
        // not). Control N50_NO_EVENT_RESET=1. The event's m_bits (its seen bits) are read by nothing: the own event is
        // never in the pool
        if o.event_reset && std::env::var_os("N50_NO_EVENT_RESET").is_none() {
            self.ai_events.push((census, sim::aievent::AIE_UNKNOWN, 0.0, [0.0; 3]));
        }
        let own = self.own.entry(census).or_default();
        let tpos = self.ins.get(j).map_or([0.0; 3], |x| x.pos);
        if let Some(v) = o.own_visible {
            sim::target::on_set_visible(&mut own.t, tg.valid, v, tpos, side.clock);
            // (lane ai21) m_40 = m_44 with the time visible
            if tg.valid && v {
                own.n40 = None;
            }
        }
        let flags = o.flags;
        if o.own_update {
            let vec = self.last.as_ref().and_then(|m| m.get(&self.seal_id(census))).and_then(|l| l.iter().find(|t| t.id == tid)).map_or([0.0; 3], |t| t.vec);
            let own = self.own.entry(census).or_default();
            own.aim.set(Some((tid, flags)));
            // (lane ai25) the copy takes the entry's flags before the aim bit is put back (func_0060A6A0's order)
            sim::target::copy_target(&mut own.t, Some((tid, vec, o.copied)), tpos, side.clock);
        }
        if let Some(sl) = self.slots.get_mut(&(census, j)) {
            sl.apply(&o);
        } else {
            self.slots.entry((census, j)).or_default().apply(&o);
        }
        if let Some((band, time)) = o.aware {
            side.aware.set_band(sim::aware::Who { asleep15: false, alive: true }, band, time, side.navy, side.delay).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// (lane aibody8) CSealCtrlAi::EnemyCallout(e, player) (seal_sensors.cpp, OVL2 0x5C9930) from OnSetTargetVisible --
    /// `flags` the caller's CTarget's as they stand at the call (the fresh bit written, 0x200 still clear). The squad
    /// (`sim::aitask::sp_unit_of` over the caller's team: CreateSinglePlayerUnits' squads, an enemy's with no parent) and
    /// its bit m_5c (1 << number; squads 2 and 3 carry Alpha's 2 too): a target the squad's bit is already on does nothing;
    /// else the bit set, CSealUnit::Notify(seal, 0, e) -> the top's DistributeNotify -> PrivateNotify(0) -> ShareTarget
    /// over the squad's SEALs in the entity order ([`Live::share_target`]); the pointing (PointsOut: m_aibit16 &&
    /// !m_aibit17) never for an enemy (InitAiBrain clears bit 16); then, unless func_00559000 (a HOLD on top with flag
    /// 0x80), PlayAiSound(snd, 1.0, AIE_UNKNOWN): the chance 1 draws nothing, PlayAt queues the sound (not modelled:
    /// noted), and -- not a Navy SEAL (PlayAiSound's AIE_GENERIC-only arm) -- func_0055FEE0 makes the AIE_VOICE event (CreateAiEvent: data_00650380 s, GetEventRange(0) = 200, not
    /// visible, at m_posW, userdata AIE_UNKNOWN 0, no sooner than the kind's rate 0 after the last: `now - last > 0`) --
    /// handed to the next frame's hearing ([`Live::voices`]). (lane aibody16) A Navy squad's Notify goes to Alpha's
    /// DistributeNotify ([`notify_units`]); its pointing is inert ([`Live::player_notify`]). Refused: a top state whose
    /// flags are not kept.
    fn enemy_callout(&mut self, census: usize, j: usize, flags: u32, side: &mut Side) -> Result<(), String> {
        let unit = sim::aitask::sp_unit_of(side.team);
        // m_5c: 1 << number, and AddSubUnit ORs Alpha's (2) into squads 2 and 3
        let bit = (1u32 << (unit & 31)) | if unit == 2 || unit == 3 { 2 } else { 0 };
        let seen = self.seen_by.entry(j).or_default();
        if *seen & bit != 0 {
            return Ok(());
        }
        *seen |= bit;
        // (lane aibody16) Notify(0): the top's DistributeNotify (Alpha's for squads 1-3), each squad's ShareTarget
        for u in notify_units(unit) {
            self.share_target(census, j, u, flags, side.clock)?;
        }
        self.told.push((census, unit, j));
        match side.top {
            None => return Err("EnemyCallout's func_00559000: the AI's state stack not known".into()),
            Some(sim::stack::HOLD) => return Err("EnemyCallout's func_00559000: a HOLD on top (its flag 0x80 not kept)".into()),
            Some(_) => {}
        }
        let pos = (side.body)(census).ok_or("EnemyCallout's voice: the caller's m_posW (its body not posed)")?.0;
        // (lane n48) the sound: a SEAL target (m_type 2) -- with no player (a terrorist's call) ENEMY_SIGHTED (62) at
        // m_posW; a Navy SEAL's (ftsGetPlayer()) by the player's own CTarget for it: held (0x200) TANGO_MOVING /
        // ENEMY_SIGHTED by the target's m_velW, else the clock from the player's facing ([`sim::tick::enemy_callout_sound`]),
        // played from no point
        if side.navy {
            if let Some(me) = self.ins.iter().position(|s| s.player) {
                if let Some(r) = &self.player.lost {
                    return Err(format!("EnemyCallout's FindTarget on the player's list: the player's sightings not computed ({r})"));
                }
                if !self.lists.list(self.seal_id(me)).iter().any(|t| t.id == self.seal_id(j)) {
                    return Err("EnemyCallout's FindTarget: the enemy not on the player's list (a null CTarget read)".into());
                }
                let held = self.slots.get(&(me, j)).is_some_and(|sl| sl.flags & 0x200 != 0);
                let (ep, _, ev) = (side.motion)(j).ok_or("EnemyCallout: the enemy's m_posW / m_velW (its body not posed)")?;
                let (pp, pq, _) = (side.motion)(me).ok_or("EnemyCallout: the player's m_posW / m_quat (its body not posed)")?;
                let snd = sim::tick::enemy_callout_sound(held, ep, ev, pp, pq, &mut *side.apply).ok_or("EnemyCallout's CQuat::Apply (VU0)")?;
                client::vocal::play_at(census, snd, None);
            } else {
                client::vocal::play_at(census, 62, None);
            }
        } else {
            client::vocal::play_at(census, 62, Some(pos));
        }
        // (lane n50) CSealCtrlAi::PlayAiSound: a Navy SEAL's makes its AI event only for AIE_GENERIC (`send = event ==
        // AIE_GENERIC`), and EnemyCallout passes AIE_UNKNOWN -- no voice event, no m_event_time write (corpseC 1667:
        // able2's callout 39, the record's in-use list empty; ours' voice taken by SEAL 5 as a POINT at 1669)
        if side.navy && std::env::var_os("N50_NAVY_VOICE").is_none() {
            return Ok(());
        }
        let last = self.voice_time.get(&census).copied().unwrap_or(0.0);
        if side.clock - last > 0.0 {
            self.voice_time.insert(census, side.clock);
            self.voices.push((census, pos, sim::aievent::AIE_UNKNOWN));
        }
        Ok(())
    }

    /// (lane n48) func_002A4A10(player, 2, 350) (fts_mission.cpp, OVL1 0x2A4A10: TickInFirefight's danger) over the player
    /// at `me`'s list as the last update left it: each living enemy SEAL with an awake AI -- holding a target (valid, its
    /// 0x200) 1.5 when that is the player, else 0.75 when it (by the list's m_distSq) or its target (by m_posW) is within
    /// 350; holding none 0.75 within 350 and alert (max(GetAiAware's band of m_aware, m_awarePending)) GENERAL or more.
    /// `ai(census)`: the AI's (awake, m_aware value, m_awarePending) as the last frame left them; None no AI; Err not known.
    pub(crate) fn player_danger(&self, me: usize, ai: &dyn Fn(usize) -> Option<Result<(bool, f32, u8), String>>) -> Result<f32, String> {
        const HUNT: f32 = 1.5;
        const NEAR: f32 = 0.75;
        let range = 350.0f32 * 350.0;
        let my_id = self.seal_id(me);
        let my_team = self.ins.get(me).ok_or("the player not in the census")?.team;
        let my_pos = self.ins[me].pos;
        // before the lists' first update the player's m_targets is the constructor's empty list
        let Some(last) = self.last.as_ref() else { return Ok(0.0) };
        let list = last.get(&my_id).ok_or("the player's target list not known")?;
        let mut danger = 0.0f32;
        for tg in list {
            let Some(j) = self.census_of(tg.id).filter(|&j| j < self.ins.len()) else { continue };
            let s = &self.ins[j];
            if !s.alive || s.team & my_team != 0 {
                continue;
            }
            let Some(a) = ai(j) else { continue };
            let (awake, value, pending) = a.map_err(|e| format!("an enemy AI (census {j}) in the player's list: {e}"))?;
            if !awake {
                continue;
            }
            let alert = sim::aware::band(value).max(pending);
            let t = self.own_tg(j);
            if t.held() {
                if t.ent == my_id {
                    danger += HUNT;
                } else if tg.dist_sq < range {
                    danger += NEAR;
                } else {
                    let tp = self.census_of(t.ent).and_then(|c| self.ins.get(c)).ok_or("an enemy AI's held target not in the census")?.pos;
                    let d = [tp[0] - my_pos[0], tp[1] - my_pos[1], tp[2] - my_pos[2]];
                    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < range {
                        danger += NEAR;
                    }
                }
            } else if tg.dist_sq < range && alert >= sim::aware::GENERAL {
                danger += NEAR;
            }
        }
        Ok(danger)
    }

    /// (lane n48) CSealCtrlAi::AcquireAiAware(other, false) (seal_ai.cpp, OVL2 0x560B20) from SensorPreTick's walk: the
    /// friend `fr`'s alertness passed on -- none from across the Navy line; a sure other's (above GENERAL) at 0.95 of its
    /// own; only a higher value, above SUSPICIOUS, into a lower band; only within 200 units (the regardless arm is the
    /// event walk's, not this) and seen -- in the view cone with the eyes' line over 0.5 -- or reached by
    /// `CanSeePoint(me, other, max(40000, (100 x other's m_5c8)^2))`. Then SetAiAware(value, 1) and by the other's band:
    /// DIRECTION its target's place an AIE_POINT event of 3 s (SetAiEvent), SPECIFIC its target's entry on this AI's list
    /// heard (0x100) and taken unless this AI's own is held or seen within 2.5 s. Seen within the band's reach, the
    /// other's hand signal by its odds (one draw; a signal made is refused: DoHandSignal not run here). The doors are the
    /// file's (ComputeLineVisibility's flag 0, CanSeePoint).
    fn acquire_ai_aware(
        &mut self,
        census: usize,
        fr: &Friend,
        maps: Option<&sim::aimap::AiMaps>,
        cone: &mut dyn FnMut() -> Result<sim::sense::Cone, String>,
        side: &mut Side,
    ) -> Result<(), String> {
        use sim::aware::{band, GENERAL, SPECIFIC};
        if side.navy != fr.navy {
            return Ok(());
        }
        // the tests that need no word of the friend's alertness first (every test is a read: the order changes nothing
        // but which unknown refuses): this AI already SPECIFIC takes nothing (`mb < ob`), nor one 200 units or more away
        let mb = side.aware.band();
        if mb >= SPECIFIC {
            return Ok(());
        }
        let mp = (side.body)(census).ok_or("AcquireAiAware: the AI's m_posW (its body not posed)")?.0;
        let op = (side.body)(fr.census).ok_or("AcquireAiAware: the friend's m_posW (its body not posed)")?.0;
        let d = [mp[0] - op[0], mp[1] - op[1], mp[2] - op[2]];
        let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        if !(dist < ACQ_NEAR_SQ) {
            return Ok(());
        }
        let other = fr.aware.clone().map_err(|e| format!("AcquireAiAware: the friend (census {})'s m_aware: {e}", fr.census))?;
        let mut oa = other.decay.value;
        let ma = side.aware.decay.value;
        let mut ob = band(oa);
        if ob > GENERAL {
            oa *= ACQ_SHARE;
            ob = band(oa);
        }
        if oa <= ma || ob <= 1 || !(mb < ob) {
            return Ok(());
        }
        let r = ACQ_RATE * other.m_5c8;
        let range = (r * r).max(ACQ_NEAR_SQ);
        let maps = maps.ok_or("AcquireAiAware: no AI maps")?;
        let from = [mp[0], mp[1] + ACQ_EYE, mp[2]];
        let to = [op[0], op[1] + ACQ_EYE, op[2]];
        let mut seen = cone()?.contains(op).0;
        if seen {
            seen = ACQ_LINE < sim::sight::line_visibility_file_doors(maps, from, to, 0);
        }
        let ok = seen || {
            let draw = &mut *side.draw;
            let mut missing = false;
            let r = sim::sight::can_see_point(maps, mp, op, range).decide(&mut || {
                draw().unwrap_or_else(|| {
                    missing = true;
                    0
                })
            });
            if missing {
                return Err("AcquireAiAware's CanSeePoint chance: the game's rand stream not carried".into());
            }
            r
        };
        if !ok {
            return Ok(());
        }
        side.aware.set_value(sim::aware::Who { asleep15: false, alive: true }, oa, 1);
        let otg = self.own_tg(fr.census);
        if otg.valid && ob >= sim::aware::DIRECTION {
            let tj = self.census_of(otg.ent).filter(|&t| t < self.ins.len()).ok_or("AcquireAiAware: the friend's target not in the census")?;
            if ob == SPECIFIC {
                let list = self.last.as_ref().and_then(|l| l.get(&self.seal_id(census))).ok_or("AcquireAiAware: the AI's target list not known")?;
                if let Some(vec) = list.iter().find(|t| t.id == otg.ent).map(|t| t.vec) {
                    let flags = self.slots.get(&(census, tj)).map_or(0, |s| s.flags) | 0x100;
                    self.slots.entry((census, tj)).or_default().flags = flags;
                    let mine = self.own_tg(census);
                    let take = if mine.valid { !mine.held() && sim::target::time_since_last_sighting(side.clock, mine.time_lost_sight) > 2.5 } else { true };
                    if take && mine.ent != otg.ent {
                        self.set_target_flags(census, tj, vec, flags, side.clock)?;
                    }
                }
            } else {
                self.ai_events.push((census, sim::aievent::AIE_POINT, 3.0, self.ins[tj].pos));
            }
        }
        let (rsq, _signal, chance) = ACQ_SIGNAL[ob as usize];
        if seen && dist < rsq && (side.chance)(chance) {
            return Err("AcquireAiAware: the friend's hand signal (DoHandSignal) not run".into());
        }
        Ok(())
    }

    /// (lane aibody8) CSealUnit::ShareTarget(seal, target, false, 0) (seal_unit.cpp, OVL2 0x5ECF90) over squad `unit`'s
    /// SEALs (the census in the entity order: InitalizeSealUnit's joins), each with an AI and the target on its list (the
    /// lists as the caller's take reads them, [`Live::last`]): the entry's 0x100 set; the AI's own target not the target:
    /// lost unless func_0060A850 and (TargetEngaged -- held, m_6a8's 0x200 -- or its last sighting within 3 s); lost: the
    /// virtual SetTarget ([`Live::set_target`]); the same: CAiTarget::SetTarget (func_0060A6A0's copy and aim bit, the last
    /// place, the time lost to sight). The caller's own entry is `flags` mid-OnSetTargetVisible: its refresh putting a
    /// different 0x800 back is refused (the rest of OnSetTargetVisible reads the word).
    fn share_target(&mut self, caller: usize, j: usize, unit: u32, flags: u32, clock: f32) -> Result<(), String> {
        let tid = self.seal_id(j);
        let tpos = self.ins.get(j).map_or([0.0; 3], |x| x.pos);
        for m in 0..self.ins.len() {
            let s = &self.ins[m];
            if s.player || sim::aitask::sp_unit_of(s.team) != unit {
                continue;
            }
            let list = self.last.as_ref().and_then(|l| l.get(&self.seal_id(m))).ok_or_else(|| format!("ShareTarget: census {m}'s target list not known"))?;
            let Some(vec) = list.iter().find(|t| t.id == tid).map(|t| t.vec) else { continue };
            let f = if m == caller { flags | 0x100 } else { self.slots.get(&(m, j)).map_or(0, |x| x.flags) | 0x100 };
            if m != caller {
                self.slots.entry((m, j)).or_default().flags = f;
            }
            let tg = self.own_tg(m);
            if tg.ent != tid {
                let lost = if tg.valid { !tg.held() && sim::target::time_since_last_sighting(clock, tg.time_lost_sight) > 3.0 } else { true };
                if lost {
                    self.set_target_flags(m, j, vec, f, clock)?;
                }
            } else {
                let own = self.own.entry(m).or_default();
                let (_, put) = own.aim.set(Some((tid, f)));
                let put = put.unwrap_or(f);
                if m == caller && put & 0x800 != f & 0x800 {
                    return Err("ShareTarget's refresh of the caller's own target put a different 0x800 on its entry mid-OnSetTargetVisible".into());
                }
                let changed = sim::target::copy_target(&mut own.t, Some((tid, vec, f)), tpos, clock);
                sim::target::set_target(&mut own.t, changed, true, tpos, clock);
                if changed {
                    own.n40 = None;
                }
                if m != caller {
                    self.slots.entry((m, j)).or_default().flags = put;
                }
            }
        }
        Ok(())
    }

    /// (lane aibody4) CSealCtrlAi::SetTarget(best) at SensorTick's end: the same entity does nothing; else CAiTarget::SetTarget
    /// (func_0060A6A0's copy and aim bits, the acquisition and sighting stamped, the last place and the time lost to sight).
    fn set_target(&mut self, census: usize, j: usize, vec: [f32; 3], frame: u32, side: &mut Side) -> Result<(), String> {
        let tid = self.seal_id(j);
        if self.own.get(&census).is_some_and(|o| o.t.ent == tid) {
            return Ok(());
        }
        let flags = self.slots.get(&(census, j)).map_or(0, |s| s.flags);
        self.set_target_flags(census, j, vec, flags, side.clock)?;
        self.set_targets.push((frame, census, j));
        Ok(())
    }

    /// CSealCtrlAi::SetTarget on a target not the AI's own with the entry's flags as they stand. (lane aibody16) A Navy
    /// SEAL's: after the copy (m_aibit17 cleared) ChooseWeapon(CAiWepHint(range)) with m_mode 1 -- m_aibit16 set and 17
    /// clear: InitAiBrain's (true, false), CreateSinglePlayerUnits' order 6 to Alpha (16 = cmd == 6) and every SP
    /// mission's fireteam_command the default 4 (no mission.rdr sets one: all twelve read); their other writers -- the
    /// player's orders 3/6/14/20 (OnCommand), the breach's push -- are not run here (no command menu). The range is
    /// CTarget::GetRange (sqrt of the entry's m_distSq); the choice is queued ([`Live::navy_choose`]) for the body's kit.
    fn set_target_flags(&mut self, census: usize, j: usize, vec: [f32; 3], flags: u32, clock: f32) -> Result<(), String> {
        let tid = self.seal_id(j);
        let navy = self.ins.get(census).is_some_and(|s| s.team & 2 != 0);
        let range = if navy {
            let list = self.last.as_ref().and_then(|l| l.get(&self.seal_id(census))).ok_or("a Navy SEAL's SetTarget: its target list not known (GetRange)")?;
            Some(list.iter().find(|t| t.id == tid).ok_or("a Navy SEAL's SetTarget: the target not on its list (GetRange)")?.dist_sq.sqrt())
        } else {
            None
        };
        let tpos = self.ins.get(j).map_or([0.0; 3], |x| x.pos);
        let own = self.own.entry(census).or_default();
        let _ = own.aim.set(Some((tid, flags)));
        let changed = sim::target::copy_target(&mut own.t, Some((tid, vec, flags)), tpos, clock);
        sim::target::set_target(&mut own.t, changed, true, tpos, clock);
        if changed {
            own.n40 = None;
        }
        if let Some(r) = range {
            self.navy_choose.push((census, r));
            self.navy_set.push((census, j));
        } else if !self.aware_said && self.ins.get(j).is_some_and(|s| s.team & 2 != 0) {
            // (lane n48) data_0066B008's once a mission: the target's squad says CHRSND_ENEMY_AWARE --
            // func_005EAF20(unit, 63, false, 1.0): the squad's live AI SEALs (m_seals: SealJoinUnit's order, the census's),
            // then each squad under it (only Alpha has any: 2, 3); a Navy SEAL plays from no point
            let unit = sim::aitask::sp_unit_of(self.ins[j].team);
            let mut seals = Vec::new();
            for u in if unit == 1 { vec![1, 2, 3] } else { vec![unit] } {
                for (c, s) in self.ins.iter().enumerate() {
                    if sim::aitask::sp_unit_of(s.team) == u && !s.player && !s.remote && s.alive {
                        if s.team & 2 == 0 {
                            return Err(format!("the squad's voice: census {c} in squad {u} is not a Navy SEAL (its m_posW not passed)"));
                        }
                        seals.push(c);
                    }
                }
            }
            client::vocal::play_squad(seals, 63);
            self.aware_said = true;
        }
        Ok(())
    }

    /// (lane aibody16) CSealCtrl::OnSetTargetVisible's Notify(0) for the player's take of an enemy (`j`): CSealUnit::Notify
    /// (seal_unit.cpp 0x5ED7B0) -> the top's DistributeNotify -> each squad's PrivateNotify(0) -> ShareTarget(player, e,
    /// false, 0) in [`notify_units`]' order. The player has no AI (GetSealCtrlAi 0: ShareTarget skips it, its place
    /// never counted), so PrivateNotify's idx stays -1 and the pointing is not reached. The pointing is inert besides:
    /// it writes the squad's UnitPointData and m_point_ticks, read only through GetMyPointOutAnimStart/TurnDir, both
    /// gated on m_unit_in_point -- which the matched r0001 code only ever clears (the constructor, CSealUnit::Tick).
    pub(crate) fn player_notify(&mut self, me: usize, j: usize, clock: f32) -> Result<(), String> {
        let team = self.ins.get(me).ok_or("the player not in the census")?.team;
        for u in notify_units(sim::aitask::sp_unit_of(team)) {
            self.share_target(me, j, u, 0, clock)?;
        }
        Ok(())
    }
}

/// (lane aibody16) The squads a CSealUnit::Notify(0/3/4) reaches, in order: the top's DistributeNotify walks its
/// sub-units (each recursively) before its own PrivateNotify -- CreateSinglePlayerUnits puts squads 2 and 3 under Alpha
/// (1), so any of 1-3 gives 2, 3, 1; every other squad has neither parent nor sub-units.
pub(crate) fn notify_units(unit: u32) -> Vec<u32> {
    if (1..=3).contains(&unit) { vec![2, 3, 1] } else { vec![unit] }
}

/// (lane ai21) func_0060FA90 on a follower's body: `SetAimPointW(point, NULL, false)` ([`sim::play::Player::ai_aim_at`]);
/// the controller's copy (m_7b0, m_7a4: read by nothing live) not kept.
/// (lane ai24) SetSprayTimer(t) on a follower: SetWeaponState(1), SetAimDirR(unit -z, false) on its body (the
/// controller's mode-2 / item / fire-mode tests the caller's), the timer on its attack words.
pub(crate) fn spray_timer(l: &mut Live, census: usize, play: &mut crate::play::Play, t: f32) -> Result<(), String> {
    play.player.ai_set_weapon_state(1).map_err(|e| format!("SetSprayTimer's SetWeaponState(1): {e}"))?;
    let cx = play.setup.ctx();
    let st = play.setup.statics(&cx);
    play.player.ai_aim_dir_r(&st, &mut play.vu0, [0.0, 0.0, -1.0], false).map_err(|e| format!("SetSprayTimer's SetAimDirR: {e}"))?;
    l.attack.get_mut(&census).ok_or("SetSprayTimer: the AI's attack words (m_spraytimer) not made")?.spray = t;
    Ok(())
}

fn body_aim(play: &mut crate::play::Play, point: Option<[f32; 3]>) -> Result<bool, String> {
    let cx = play.setup.ctx();
    let st = play.setup.statics(&cx);
    play.player.ai_aim_at(&st, &mut play.vu0, point).map_err(|e| e.to_string())
}

impl Live {
    /// (lane ai21) CZKit's fire frame for an AI's pull (seal_kit.cpp, one per projectile): the direction's source
    /// (`sim::aifire::dir_src`: the aim point valid and func_005DEE90 past 0.9 or prone, else m_aim_dir), the fire
    /// position (m_curr_firepos placed; GetFirepointPos by name refused), CSealCtrlAi::PerturbAimVector
    /// (`m_target.ModifyAimDir(v, m_fire.m_spread)`: the own target's range, m_40 / m_44 and its noise -- held by
    /// aifire_record), turned back by m_quat. Returns each projectile's (from, world direction); `n44` the
    /// constructor's count, `draw` the game's stream.
    /// (lane n50) What `ai_rounds`' aim draw count reads ([`sim::aifire::AimCount`]), as it stands before the body's
    /// Tick: the spread, the target's distance, the wide shots left. None: the fire parameters not carried.
    pub(crate) fn aim_count(&self, census: usize, n44: i32) -> Option<sim::aifire::AimCount> {
        let spread = self.attack.get(&census)?.fire.spread;
        let tg = self.own_tg(census);
        let dist_sq = tg.vec[0] * tg.vec[0] + tg.vec[1] * tg.vec[1] + tg.vec[2] * tg.vec[2];
        let own = self.own.get(&census);
        let n44 = own.and_then(|o| o.n44).unwrap_or(n44);
        let n40 = own.and_then(|o| o.n40).unwrap_or(n44);
        Some(sim::aifire::AimCount::of(dist_sq, n40, spread))
    }

    pub(crate) fn ai_rounds(&mut self, census: usize, play: &mut crate::play::Play, n: u32, n44: i32, at: Option<[f32; 3]>, draw: &mut dyn FnMut() -> i32) -> Result<Vec<([f32; 3], [f32; 3])>, String> {
        let spread = self.attack.get(&census).ok_or("the AI's fire parameters (m_fire) not carried")?.fire.spread;
        let tg = self.own_tg(census);
        let own = self.own.entry(census).or_default();
        let p = &play.player;
        let a = p.aim;
        if !a.firept {
            return Err("the AI's fire point (m_curr_firept clear: GetFirepointPos by name) not written".into());
        }
        // GetFP: m_curr_firepos + m_posW as the kit's fire frame sees it -- before the body's Tick moves it (`at`)
        let pos = at.unwrap_or(p.pos);
        let from = [a.firepos[0] + pos[0], a.firepos[1] + pos[1], a.firepos[2] + pos[2]];
        let quat = sim::body::Quat(p.quat.0);
        let src = sim::aifire::dir_src(a.point_valid, a.dot(), p.body.stack.state as u32, a.point, a.dir, false).map_err(str::to_string)?;
        let dist_sq = tg.vec[0] * tg.vec[0] + tg.vec[1] * tg.vec[1] + tg.vec[2] * tg.vec[2];
        let n44 = own.n44.unwrap_or(n44);
        let mut t = sim::aifire::AimTarget { dist_sq, dist: 0.0, flags: 0, n40: own.n40.unwrap_or(n44), n44, noise: own.noise };
        let mut out = vec![];
        for _ in 0..n {
            let (_, w) = sim::aifire::fire_dir(&mut play.vu0, &quat, src, from, &mut t, spread, draw).map_err(str::to_string)?;
            out.push((from, w));
        }
        own.n40 = Some(t.n40);
        own.noise = t.noise;
        Ok(out)
    }
}

impl Live {
    /// (lane aibody7) CSealCtrl::PreTick's UpdateViewCone + the base SensorPreTick for the player at census `me`, over its
    /// list as THIS frame's UpdateTargetList left it (PreTickAll runs before the entities' PreTicks), nearest first: the
    /// walk ends at the first target past m_visrange; a SEAL `perceive` answers (`sim::sense::perceives_player`: no team
    /// test) asks its ray, one it does not fades, its ray dropped, OnSetTargetVisible(false, fresh) -- the base's (flags
    /// only). A turret within range: one TurretSensed refuses; another is not perceivable (its fade unread by anything).
    /// First the snoozer's view is kept (the cone and visibilities the last frame left).
    pub(crate) fn player_pre_tick(
        &mut self,
        me: usize,
        cone: Result<sim::sense::Cone, String>,
        visrange: f32,
        dt: f32,
        perceive: &mut dyn FnMut(usize, f32) -> Result<Option<([f32; 3], [f32; 3])>, String>,
    ) -> Result<(), String> {
        if let Some(r) = &self.player.lost {
            self.player.snap = None;
            return Err(r.clone());
        }
        self.player.sum_read = self.player.sum;
        let list: Vec<sim::tlist::Tgt> = self.lists.list(self.seal_id(me)).to_vec();
        self.player.snap = self.player.cone.map(|c| {
            (c, list.iter().filter_map(|t| self.census_of(t.id)).map(|j| (j, self.slots.get(&(me, j)).map_or(0.0, |s| s.vis))).collect())
        });
        let r: Result<(), String> = (|| {
            if let Some(r) = &self.refused {
                return Err(format!("the target lists: {r}"));
            }
            let cone = cone?;
            self.player.cone = Some(cone);
            let range = visrange * visrange;
            let tid0 = self.turrets.len() as u32;
            for tg in &list {
                if !(tg.dist_sq <= range) {
                    break;
                }
                let Some(j) = self.census_of(tg.id) else {
                    if self.turrets.get(tg.id as usize).is_some_and(|t| t.sensed) {
                        return Err("a sensed turret within the player's view range".into());
                    }
                    continue;
                };
                if !self.ins.get(j).is_some_and(|s| s.alive) {
                    continue;
                }
                self.player.counts[0] += 1;
                let p = perceive(j, tg.dist_sq).map_err(|e| format!("census {j} within its view range, the perception refused: {e}"))?;
                let sl = self.slots.entry((me, j)).or_default();
                if p.is_some() {
                    self.player.counts[1] += 1;
                }
                sim::rayframe::pre_tick(&mut self.pool, sl, p, self.turrets.len() as u32 + me as u32, tid0 + j as u32, dt);
                if p.is_none() {
                    sl.flags = sim::seen::on_visible_base(sl.flags, true, false);
                }
            }
            Ok(())
        })();
        if let Err(e) = &r {
            self.player_lose(me, e.clone());
        }
        r
    }

    fn player_lose(&mut self, me: usize, e: String) {
        self.player.lost.get_or_insert(e);
        self.player.cone = None;
        self.player.sum = None;
        let mine: Vec<(usize, usize)> = self.slots.keys().filter(|k| k.0 == me).copied().collect();
        for k in mine {
            if let Some(mut sl) = self.slots.remove(&k) {
                self.pool.drop(&mut sl.ray);
            }
        }
    }

    /// (lane aibody7) The base CSealCtrl::SensorTick for the player (its PostTick's): m_targetSum the enemies flagged
    /// 0x200 (counted before the take), each registered ray taken (`inputs` with the player's m_aiParams: AI_PARAMS()'s
    /// visual_sens 1, visual_range SetViewRange's; the binoculars' or a scope's range x 0.1), OnSetTargetVisible(seen,
    /// the ray: never fresh) -- a seen enemy tells the player's squads (CSealUnit::Notify(0) -> DistributeNotify ->
    /// ShareTarget: every Navy AI's targets -- not applied: `told`); the offline anchors (a hostage's or escortee's,
    /// a turret's) are the HUD's. SetTarget is the base's empty one; m_targetThreat is read by no player code.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn player_sense_tick(
        &mut self,
        me: usize,
        frame: u32,
        mats: &sim::material::Materials,
        w: &[[f32; 7]; 4],
        c: &sim::vis::Consts,
        inputs: &mut dyn FnMut(usize, f32, [f32; 3], [f32; 3]) -> Result<sim::sight::Inputs, String>,
        invisible: &dyn Fn(usize) -> bool,
    ) -> Result<Vec<usize>, String> {
        if let Some(r) = &self.player.lost {
            return Err(r.clone());
        }
        let team = self.ins.get(me).map(|s| s.team).ok_or("the player not in the census")?;
        let list: Vec<sim::tlist::Tgt> = self.lists.list(self.seal_id(me)).to_vec();
        let mut sum = 0u32;
        let mut told = vec![];
        let mut res = Ok(());
        for tg in &list {
            let Some(j) = self.census_of(tg.id) else { continue };
            let Some(s) = self.ins.get(j) else { continue };
            if !s.alive {
                continue;
            }
            let friendly = s.team & team != 0;
            let k = (me, j);
            if !friendly && self.slots.get(&k).is_some_and(|sl| sl.flags & 0x200 != 0) {
                sum += 1;
            }
            if self.slots.get(&k).is_none_or(|sl| sl.ray == 0) {
                continue;
            }
            let d = tg.dist_sq;
            let hits = &self.hits;
            let sl = self.slots.get_mut(&k).unwrap();
            let mut inp = |a: [f32; 3], b: [f32; 3]| inputs(j, d, a, b);
            match sim::rayframe::take(&mut self.pool, sl, &|i| hits.get(i).cloned().flatten(), mats, &mut inp, w, c, invisible(j)) {
                Ok(Some(Some(a))) => {
                    self.player.counts[2] += 1;
                    if !friendly {
                        self.player.enemy_take.get_or_insert((frame, j));
                    }
                    let was = sl.flags & 0x200 != 0;
                    sl.flags = sim::seen::on_visible_base(sl.flags, false, a.seen);
                    if a.seen {
                        self.player.counts[3] += 1;
                        if !was {
                            self.player.sightings.push((frame, j));
                        }
                        if !friendly {
                            self.player.counts[4] += 1;
                            told.push(j);
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    res = Err(format!("the ray's answer for census {j}: {e}"));
                    break;
                }
            }
        }
        if let Err(e) = res {
            self.player_lose(me, e.clone());
            return Err(e);
        }
        self.player.sum = Some(sum);
        Ok(told)
    }
}
