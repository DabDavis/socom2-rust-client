//! Lane aibody3: the sensor ray's frame for one (viewer, target) pair -- the stages lanes sense..sense5 held to their
//! records one at a time, put together in the game's order and carried on their own outputs:
//!
//! 1. **SensorPreTick** (CSealCtrlAi's, seal_sensors.cpp OVL2 0x5CBA20; ai_pre_tick): an enemy `_GetTargetPerception`
//!    perceives ([`crate::sense::perceives`]) asks its ray (`RequestRay`: [`Pool::request`] from the viewer's head,
//!    `GetHeadPosW`, to the target's neck, `GetNeckPosW` -- both the LAST frame's pose: [`crate::dipool::part_w`]);
//!    one it does not fades (`_visDecay` x the visibility: [`crate::sense::fade`]), its ray dropped
//!    ([`Pool::drop`]) and `OnSetTargetVisible(t, false, 0)` ([`crate::seen::on_visible`], fresh: no ray).
//! 2. **target_pretick** (func_0060BC40 at 4.8): [`Pool::pre_tick`] -- the caller's; each registered ray answered by
//!    the world's delayed batch (`Collide::batch`: type 2, every region, character hits off, the viewer's node
//!    ignored -- the caller's too).
//! 3. **SensorTick** (CSealCtrl's, OVL2 0x5C9B30) on a registered slot: [`Pool::take`]; with a DiIntersect,
//!    func_0060AA20 ([`crate::sight::answer`] over func_0060B120's [`crate::vis::line_left`] of the ray's hits) blended
//!    in by the ray's age ([`crate::vis::blend`]: the limits and threshold OVL2's), a hidden SEAL never seen
//!    (`m_invisible`), then `OnSetTargetVisible(t, seen, di)` -- fresh `di ? diNonVolCount > 0 : true`, and SOCOM II's
//!    diNonVolCount is a static nothing writes (seal_sensors.cpp: 0): a ray's sighting is never fresh.
//! 4. **target_post_tick**: [`Pool::post_tick`] -- the caller's.
//!
//! What OnSetTargetVisible asks of the AI (the react test's draw, the callouts, SetAiAware, the lost event, its own
//! target) is handed back in [`crate::seen::SeenOut`]: the caller applies it or refuses.
use crate::dipool::{P, Pool};
use crate::{seen, sense, sight, vis};

/// A target slot as the viewer's CTarget holds it (the fields the frame writes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot {
    /// m_unk28: its request (the pool's arena index + 1; 0 none)
    pub ray: usize,
    pub vis: f32,
    pub aware: f32,
    pub flags: u32,
    /// m_unk20: the clock at its last fresh sighting
    pub unk20: f32,
}

/// SensorPreTick on an enemy: `Some((head, neck))` perceived -- its ray asked (re-aimed when it has one); `None` not
/// perceived -- the fade, the ray dropped. The caller then runs OnSetTargetVisible(false, no ray: fresh) for the
/// second ([`seen::on_visible`], [`Slot::apply`]).
pub fn pre_tick(pool: &mut Pool, s: &mut Slot, perceived: Option<(P, P)>, viewer: u32, target: u32, dt: f32) {
    match perceived {
        Some((head, neck)) => pool.request(&mut s.ray, head, neck, viewer, target, target),
        None => {
            let (a, v) = sense::fade(s.vis, dt);
            s.aware = a;
            s.vis = v;
            pool.drop(&mut s.ray);
        }
    }
}

/// The ray's answer as SensorTick works it out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    /// func_0060B120's line left
    pub left: f32,
    /// func_0060AA20's (m_aware)
    pub x: f32,
    /// the visibility after the blend
    pub vis: f32,
    pub seen: bool,
    pub age: f32,
}

/// SensorTick's take on a slot: `Ok(None)` when its request is not registered (nothing done), `Ok(Some(None))` when
/// registered without a DiIntersect (taken, no visibility worked out), else the answer -- written into the slot
/// (m_aware, m_visibility). `hits` the DiIntersect's (by index); `inp` func_0060AA20's other inputs from the ray's
/// tail and tip (the line visibility, the fog's: ComputeLineVisibility and GetFogVisibility take the DiIntersect's
/// ends) -- its `left`, `vis` and `flags` filled here (the line left, the slot's visibility and flags);
/// `invisible` the target SEAL's m_invisible.
#[allow(clippy::too_many_arguments)]
pub fn take(
    pool: &mut Pool,
    s: &mut Slot,
    hits: &dyn Fn(usize) -> Option<Vec<vis::Hit>>,
    mats: &crate::material::Materials,
    inp: &mut dyn FnMut(P, P) -> Result<sight::Inputs, String>,
    w: &[[f32; 7]; 4],
    c: &vis::Consts,
    invisible: bool,
) -> Result<Option<Option<Answer>>, String> {
    let ends = s.ray.checked_sub(1).map(|q| (pool.reqs[q].tail, pool.reqs[q].tip));
    let Some(t) = pool.take(&mut s.ray) else { return Ok(None) };
    let Some((index, age)) = t else { return Ok(Some(None)) };
    let (tail, tip) = ends.ok_or("the request's ends")?;
    let hits = hits(index).ok_or("the DiIntersect's hits not answered")?;
    let left = vis::line_left(tail, &hits, mats)?;
    let i = inp(tail, tip)?;
    let (x, _) = sight::answer(&sight::Inputs { left, vis: s.vis, flags: s.flags, ..i }, w);
    let (x, v, mut seen) = vis::blend(x, age, s.vis, c.lo, c.hi, c.seen);
    s.aware = x;
    s.vis = v;
    if invisible {
        seen = false;
    }
    Ok(Some(Some(Answer { left, x, vis: v, seen, age })))
}

impl Slot {
    /// OnSetTargetVisible's flags and sighting time written back (`o` [`seen::on_visible`]'s).
    pub fn apply(&mut self, o: &seen::SeenOut) {
        self.flags = o.flags;
        self.unk20 = o.unk20;
    }
}
