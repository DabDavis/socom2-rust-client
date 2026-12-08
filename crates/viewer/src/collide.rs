//! Lane ai13: CollidePlayers live -- the scheduler's "body_collide_tick" (func_0054F570, seal.cpp) between every
//! SEAL's entity_tick (ComputeNextPosition's motion `m_f44`) and any entity_preposttick, for the player and the
//! followers (`sim::players::collide_players`, func_0054F7E0, held to the records' `[ai] C`/`D` lines by
//! `tests/players_record.rs`). Each body's tick is split there (`sim::play::Player::tick_first` /
//! `tick_second`; the followers' parked by `Play::step_with` and finished by `Play::resume` once all of them reached
//! it). The meeting's alerts (func_00558440 with 0x64FCC8 and the avoid flag data_0066AAC0 -- OVL2 .bss with no
//! writer: 0, as every collide raise of the meets has it) go on the followers' alert records after the frame.
//!
//! What the collide reads that this side computes otherwise, said:
//! - the target list (`m_targets`): every other SEAL, its `m_distSq` as UpdateTargetList's `CTarget::Update` (the
//!   node places at the frame's PreTickAll -- unchanged until PrePostTick: the places here). Its ORDER is the round
//!   robin's sort (not run live): an answer is taken only when every order of the SEALs the gate passes gives it
//!   (else refused, by name).
//! - an enemy's m_wep_seq weight is not computed (its body's kit is not ticked): an answer is taken only when both
//!   weights (0 and 1: under and over the 0.05 test) give it.
//! - the player ticks before the walk and the followers after it (the viewer's frame), so the player's collide reads
//!   each follower's state and weight as its LAST tick left them (the game: after its Tick this frame); the
//!   followers' collides read the player's as its tick had them at its own collide. The player's answer is asked
//!   again once the followers reached theirs: a difference is counted and said (`player_stale`).
//! - the followers' m_check_player_collision is SensorPreTick's (seal_sensors.cpp: a living SEAL in the AI's target
//!   list within data_00650A08 by `m_distSq` -- the list as the LAST frame's UpdateTargetList left it, ai_pre_tick
//!   running before PreTickAll); m_bit13 (CTCreate's, vehicles only) and data_0066B1A8 (no writer) 0; off on a ladder.
use sim::players::{Me, Other, Out, Target};

/// The collide's tunings (OVL2 data): two AIs' share of their radii (0x64FCC0), the alert's amount (0x64FCC8),
/// the motion under which the call is skipped, squared (0x64FCD0), SensorPreTick's reach, squared (0x650A08).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CollideK {
    pub meet: f32,
    pub amount: f32,
    pub stop_sq: f32,
    pub sense_sq: f32,
}

impl CollideK {
    pub(crate) fn new(o: &overlay::Overlay) -> Option<CollideK> {
        let w = |va: u32| o.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        Some(CollideK { meet: w(0x0064_FCC0)?, amount: w(0x0064_FCC8)?, stop_sq: w(0x0064_FCD0)?, sense_sq: w(0x0065_0A08)? })
    }
}

/// A SEAL as another's CollidePlayers reads it: its entity id (its place in the walk's census + 1), node place,
/// state, weight (`None`: not computed), whether an AI drives it, alive.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub id: u32,
    pub pos: [f32; 3],
    pub state: i32,
    pub weight: Option<f32>,
    pub ai: bool,
    pub alive: bool,
    /// its node tree's box's longest corner from its place (infinite: no node)
    pub reach: f32,
}

/// A SEAL's node tree's box's longest corner from its origin (the character walk culls by that box).
pub(crate) fn reach(world: Option<&gamez::world::World>, child: Option<usize>) -> f32 {
    let Some(n) = child.and_then(|c| world?.tree.children.get(c)) else { return f32::INFINITY };
    let b = n.bbox();
    let mut r = 0.0f32;
    for x in [b[0], b[3]] {
        for y in [b[1], b[4]] {
            for z in [b[2], b[5]] {
                r = r.max((x * x + y * y + z * z).sqrt());
            }
        }
    }
    if r.is_finite() { r } else { f32::INFINITY }
}

/// The collide's counts over the run.
#[derive(Clone, Debug, Default)]
pub(crate) struct Counts {
    pub calls: usize,
    pub moved: usize,
    pub alerts: usize,
    pub player_stale: usize,
    pub enemy_told: usize,
    /// (lane ai14) down probes asked with the bodies near posed into their batch
    pub probe_chars: usize,
    /// (lane ai14) of those, asked again on the frame's end bodies: answered otherwise / a body not posed
    pub probe_stale: usize,
    pub probe_unposed: usize,
}

fn dist_sq(me: [f32; 3], at: [f32; 3]) -> f32 {
    let v = [at[0] - me[0], at[1] - me[1], at[2] - me[2]];
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

/// The gate's widest reach (dist_sq): both radii at their largest (prone 8, the weapon's 1.75), the player's reach.
fn widest(me: &Me) -> f32 {
    let reach = if me.player { me.firepos[0] * me.firepos[0] + me.firepos[2] * me.firepos[2] } else { 0.0 };
    let r = 8.0 * 1.75 * 2.0;
    2.5 * (r * r + reach)
}

/// func_0054F7E0 on `me` with the SEALs `seen` as its targets (itself left out), held to every target order and
/// unknown weight that could change it.
///
/// (lane sense4) `order`: the SEAL's live target list (`tlist.rs`: the Seen ids of the SEALs in it, in its order) --
/// then the targets are those, in that order (an asleep SEAL is in no list), and only the weights are tried.
pub(crate) fn collide_one(me: &Me, seen: &[Seen], meet: f32, order: Option<&[u32]>) -> Result<Out, &'static str> {
    let mut targets: Vec<(Target, Option<()>)> = vec![];
    let listed: Vec<&Seen> = match order {
        Some(o) => o.iter().filter_map(|id| seen.iter().find(|s| s.id == *id && s.id != me.id)).collect(),
        None => seen.iter().filter(|s| s.id != me.id).collect(),
    };
    for s in listed {
        let d = dist_sq(me.pos, s.pos);
        let other = Other { active: true, state: s.state, weight: s.weight.unwrap_or(0.0), pos: s.pos, ai: s.ai, carries_me: false, carried_by_me: false };
        targets.push((Target { id: s.id, ty: sim::tlist::ENT_TYPE_SEAL, dist_sq: d, seal: Some(other) }, s.weight.is_none().then_some(())));
    }
    let near: Vec<usize> = (0..targets.len()).filter(|&i| targets[i].0.dist_sq < widest(me)).collect();
    let unknown: Vec<usize> = near.iter().copied().filter(|&i| targets[i].1.is_some()).collect();
    if near.len() > 4 || unknown.len() > 3 {
        return Err("CollidePlayers: more than four SEALs within reach (the orders and weights not all asked)");
    }
    let base: Vec<Target> = targets.into_iter().map(|t| t.0).collect();
    let mut first: Option<Out> = None;
    for wmask in 0..(1u32 << unknown.len()) {
        let mut ts = base.clone();
        for (b, &i) in unknown.iter().enumerate() {
            if let Some(s) = ts[i].seal.as_mut() {
                s.weight = if wmask >> b & 1 != 0 { 1.0 } else { 0.0 };
            }
        }
        let ps = if order.is_some() { vec![near.clone()] } else { perms(&near) };
        for perm in ps {
            let mut t2 = ts.clone();
            for (slot, &from) in near.iter().zip(&perm) {
                t2[*slot] = ts[from].clone();
            }
            let o = sim::players::collide_players(me, &t2, meet)?;
            let mut alerts = o.alerts.clone();
            alerts.sort_unstable();
            match &first {
                None => first = Some(o),
                Some(f) => {
                    let mut fa = f.alerts.clone();
                    fa.sort_unstable();
                    let bits = |v: [f32; 3]| v.map(f32::to_bits);
                    if bits(f.f44) != bits(o.f44) || bits(f.m1350) != bits(o.m1350) || f.moved != o.moved || f.alt_chars != o.alt_chars || fa != alerts {
                        return Err(if wmask != 0 {
                            "CollidePlayers: an enemy SEAL's weapon weight (m_wep_seq, its kit not ticked) changes the answer"
                        } else {
                            "CollidePlayers: two SEALs met at once (the target list's order, the round robin's sort, not computed live)"
                        });
                    }
                }
            }
        }
    }
    first.ok_or("CollidePlayers: no answer")
}

/// Every order of `v`'s items (Heap's algorithm; `v` at most four long).
fn perms(v: &[usize]) -> Vec<Vec<usize>> {
    fn go(k: usize, a: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if k <= 1 {
            out.push(a.clone());
            return;
        }
        for i in 0..k {
            go(k - 1, a, out);
            if k % 2 == 0 { a.swap(i, k - 1) } else { a.swap(0, k - 1) }
        }
    }
    let mut out = vec![];
    let mut a = v.to_vec();
    go(a.len(), &mut a, &mut out);
    out
}

/// The followers' m_check_player_collision from SensorPreTick's target walk: a living SEAL within `sense_sq` of the
/// AI by the list's `m_distSq` (`last`: the SEALs' places at the last frame's PreTickAll; None before there was one:
/// the list not yet made -- false).
pub(crate) fn sensor_check(me: u32, last: Option<&[Seen]>, sense_sq: f32) -> bool {
    let Some(last) = last else { return false };
    let Some(mine) = last.iter().find(|s| s.id == me) else { return false };
    last.iter().filter(|s| s.id != me && s.alive).any(|s| dist_sq(mine.pos, s.pos) <= sense_sq)
}

/// body_collide_tick's gate before the call: the motion all but stopped (squared under 0x64FCD0) skips it.
pub(crate) fn moving(f44: [f32; 3], stop_sq: f32) -> bool {
    !(f44[0] * f44[0] + f44[1] * f44[1] + f44[2] * f44[2] < stop_sq)
}

/// (lane ai14) A SEAL's body as the down probes' batch meets it: the PostTick batch (every SEAL's down probe in one
/// GetIntersectBatch, before any SEAL's SetPosition) meets each body as the LAST frame's end left it -- the records'
/// probes are `[di] B` lines before the player's `e` line, hitbox_record's early rays, held there over the bodies of
/// the frame before. So every SEAL's body is taken at the frame's start (before the player's tick) and used for every
/// probe of the frame. `src` the inputs of `sim::aipose::char_node` (its world child, parts, quaternion, held weapon's
/// node, satchel shown); None where this side does not pose the body for the collision (an `aibody` SEAL: refused
/// when its box can reach the probe).
pub(crate) struct ProbeBody {
    pub id: u32,
    pub pos: [f32; 3],
    pub reach: f32,
    pub src: Option<BodySrc>,
}

pub(crate) struct BodySrc {
    pub child: usize,
    pub parts: sim::pose::Parts,
    pub quat: [f32; 4],
    pub held: Option<&'static [u8]>,
    pub satchel: bool,
    /// (lane aibody2) the body's look as Tick_0 last left it (an AI's `m_look.m_curr_dir`; a body with no CLook
    /// state straight ahead only when its look is done -- else `None`) and its `m_velW` (the frame's start: the
    /// sensing pass's reads)
    pub look: Option<[f32; 3]>,
    pub vel_w: [f32; 3],
    pub node_pos: [f32; 3],
    /// (lane aibody3) `GetStance(false)`: `m_state` (func_0060AA20's factor 4)
    pub stance: u32,
    /// (lane aibody3) `m_invisible` (SensorTick: a hidden SEAL is never seen) -- no live writer in --play
    pub invisible: bool,
    /// (lane aibody15) `m_1458`, the aim point as the body's last PrePostTick left it (HandleEvent's comrade's shot)
    pub aim: [f32; 3],
}

/// The item in hand's node (PostCreateSeal's name by its fire class: rifle, pistol, launcher; a grenade's or no
/// item: none).
pub(crate) fn held_node(kit: &sim::kit::Kit) -> Option<&'static [u8]> {
    let id = kit.items.get(usize::try_from(kit.selected).ok()?)?.0;
    match gamez::chars::fire_class(u8::try_from(id).ok()?) {
        c @ (1 | 2 | 4) => Some(gamez::chars::item_node_name(c)),
        _ => None,
    }
}

/// CZKit::PostSetupItems' EnableMPBombGear (`sim::kit::mp_bomb_gear`'s test on the live kit): an item 152 or 154
/// with a magazine holding rounds. The caller takes it at the SEAL's first frame (the mission's start) and keeps it
/// (EnableMPBombGear's other callers -- the bomb planted -- not run here).
/// (lane n50) The item's id is its weapon's (`kit.weapons[i].id`): `kit.items` holds fire classes, so the test read them
/// before and no SEAL ever wore the satchel here (corpseC's player carries 152 with a round). Control
/// `N50_SATCHEL_BY_CLASS=1` (the old test).
pub(crate) fn satchel_worn(kit: &sim::kit::Kit) -> bool {
    if std::env::var("N50_SATCHEL_BY_CLASS").is_ok_and(|v| v == "1") {
        return kit.items.iter().enumerate().any(|(i, &(id, _))| (id == 152 || id == 154) && kit.reloads.get(i).is_some_and(|r| r.iter().any(|&n| n > 0)));
    }
    kit.weapons.iter().enumerate().any(|(i, w)| {
        w.as_ref().is_some_and(|w| w.id == 152 || w.id == 154) && kit.reloads.get(i).is_some_and(|r| r.iter().any(|&n| n > 0))
    })
}

impl BodySrc {
    /// (lane aibody2) `GetHeadPosW` / `GetNeckPosW`: the part through the node's matrix (`sim::dipool::part_w`), and the
    /// node's matrix (the frame's start: the sensing pass runs before the bodies' tick -- eyes_record's measure).
    pub(crate) fn part_w(&self, vu0: &mut sim::body::Vu0, name: &str) -> Result<([f32; 3], [f32; 16]), &'static str> {
        let m = sim::throw::node_matrix(&self.quat, self.node_pos);
        Ok((sim::dipool::part_w(&self.parts, vu0, &m, name)?, m))
    }

    pub(crate) fn of(child: usize, pl: &sim::play::Player, satchel: bool) -> BodySrc {
        let look = pl.ai_look.map(|l| l.curr_dir).or(pl.look.look_done.then_some(pl.look.look_dir));
        BodySrc { child, parts: pl.ps.parts.clone(), quat: pl.quat.0, held: held_node(&pl.body.kit), satchel, look, vel_w: pl.vel_w, node_pos: pl.pos, stance: pl.body.stack.state as u32, invisible: false, aim: pl.aim.point }
    }
}

/// The bodies `me`'s down probe can meet (`at` its place, `step` its motion's horizontal length): every other SEAL
/// whose node tree's box reaches the probe (`chars_far`'s test), posed for the collision in the cells' list order
/// (the later entity first, as `common::chars`' order), each with whether its SEAL is down or dead; None (refused)
/// when one of them is not posed here.
pub(crate) fn probe_chars(
    bodies: &[ProbeBody],
    seals: &std::collections::HashMap<usize, gamez::chars::Seal>,
    person: usize,
    me: u32,
    at: [f32; 3],
    step: f32,
) -> Option<(Vec<gamez::node::Node>, Vec<bool>)> {
    let mut near: Vec<&ProbeBody> = bodies
        .iter()
        .filter(|b| {
            let (dx, dz) = (b.pos[0] - at[0], b.pos[2] - at[2]);
            let r = b.reach + step;
            b.id != me && dx * dx + dz * dz <= r * r
        })
        .collect();
    near.sort_by(|a, b| b.id.cmp(&a.id));
    near.iter()
        .map(|b| {
            let s = b.src.as_ref()?;
            let shown: &[&[u8]] = if s.satchel { &[b"Satchel"] } else { &[] };
            sim::aipose::char_node(seals.get(&s.child)?, &s.parts, s.quat, b.pos, person, s.held, shown).ok()
        })
        .collect::<Option<Vec<_>>>()
        // (lane n50) each body's m_state down (2) or dead (8): SealProcessAltitude stands only on such a SEAL
        .map(|n| (n, near.iter().map(|b| b.src.as_ref().is_some_and(|s| s.stance == 2 || s.stance == 8)).collect()))
}
