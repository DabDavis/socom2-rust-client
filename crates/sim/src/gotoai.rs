//! Lane aigoto: an AI SEAL moved by ai::GOTO with no record -- the controller's route and its mode-3 frame, the
//! pieces the follow's frame (`crate::followai`) does not take: CSealCtrlAi::SetRoute(loc) (OVL2 0x5623B0) and
//! SetRoute(locs, n) (0x562200) on the planner (`crate::aipath::register`), func_0056C080 (the leg deployed),
//! func_005628F0 (the route given up), func_005629B0 (the path free), GetDefaultRouteType for an enemy, and
//! CSealCtrlAi::PreTick's mode-3 arm: func_00556370 (the alert's tick, its true answer mode 4's CreepTick(dT, false)),
//! PathFollowTick (`crate::ai::path_follow_tick`; a plan still under way StopThrottles + CreepTick(dT, true); no
//! points: func_0056C080(here), StopThrottles, SetAiMode(1)), func_0056C550's ramp (`crate::ai::approach`), and
//! PostTick's delayed stance (DoSetStance once m_280 runs out). Mode 1's frame (func_00567690: the glance's countdown,
//! then CreepTick) is written as far as its countdown; the glance's look refuses.
//!
//! The controller's words ride in a [`Follower`] (the follow's own words -- its step machine -- unread here): the
//! path, the leg, the throttles and their goals, m_speed, the stance words, m_mapLocValid, the goal, the alert.

use crate::aimap::{AiMaps, Loc};
use crate::aipath::{self, World};
use crate::followai::{self, AlertIn, Body, Follower, Out};

/// A controller fresh for ai::GOTO: CSealCtrlAi's constructor's words as the follow's frame reads them, the leg in
/// mode 3, the 0x264 bits clear (not a Navy SEAL; m_aibit2 / m_aibit3 the constructor's false: none of their
/// writers runs record-free for an enemy), the stack word m_14 0 (read only by a goal of type 4), m_do_aimap_collide
/// InitAiBrain's true.
pub fn mover(here: Option<Loc>) -> Follower {
    let mut f = Follower::new([0, 0]);
    f.leg = crate::ai::LegIn { mode: 3, ss: 0, bits: 0, speed: 1.0, ..Default::default() };
    f.bit2 = Some(false);
    f.here = here;
    // (lane ai8) InitAiBrain's SetDoAiMapCollide(true) (the constructor's false before it)
    f.collide = true;
    f
}

/// GetDefaultRouteType (OVL2 0x5627E0) for a SEAL that is not a Navy SEAL: offline, a restrained one the
/// restrained planner, else the basic one.
pub fn enemy_route_type(restrained: bool) -> u32 {
    if restrained { aipath::PATH_RESTRAINED } else { aipath::PATH_BASIC }
}

/// DropRoute (an inline) and func_005628F0 (the route given up): AbortPathPlan, Clear, and when it cleared the
/// default kind with bias 1 and no search limit. Returns Clear's answer.
pub fn drop_route(w: &World, f: &mut Follower) -> Result<bool, &'static str> {
    f.path.abort_plan(w)?;
    let cleared = f.path.clear(w)?;
    if cleared {
        if f.path.set_path_type(aipath::PATH_DEFAULT) {
            f.path.type_bias = 1.0;
        }
        f.path.search_limit = 0;
    }
    Ok(cleared)
}

/// The invalid cell's x and y (CAiMapLoc::invalid: every bit).
fn invalid(l: Loc) -> bool {
    l.x == 0x1fff && l.y == 0x1fff
}

/// CSealCtrlAi::SetRoute: one cell (0x5623B0: the invalid cell dropped; the cell it stands on dropped and still a
/// route; a traversable cell planned to) or a list (0x562200: RegisterPathPlan through them) from m_mapLocValid --
/// on success the planner's kind with bias 1 (0 for the stealth planner past 200 cells: one cell only), the search
/// limit and m_pathTolerance 0, and for one cell func_0056C080 from the start. The SetAiMode(3) it makes on success is
/// the caller's (it runs before the kind is set: nothing between reads them). Returns `ok`.
pub fn set_route(c: &aipath::Consts, w: &World, f: &mut Follower, cells: &[Loc], route_type: u32) -> Result<bool, String> {
    let start = f.here.ok_or("SetRoute: m_mapLocValid never found")?;
    if let [loc] = cells {
        let loc = *loc;
        let mut ok = false;
        if invalid(loc) {
            drop_route(w, f)?;
            return Ok(false);
        }
        if start.x == loc.x && start.y == loc.y {
            ok = true;
            drop_route(w, f)?;
        } else if w.maps.map(loc.map).and_then(|m| m.cell(loc)).is_some_and(crate::aimap::Map::traversable) {
            drop_route(w, f)?;
            ok = aipath::register(c, w, start, &[loc], &mut f.path)?;
        }
        if ok {
            if f.path.set_path_type(route_type) {
                f.path.type_bias = 1.0;
            }
            if f.path.path_type == aipath::PATH_STEALTH && start.x.abs_diff(loc.x) + start.y.abs_diff(loc.y) > 200 {
                f.path.type_bias = 0.0;
            }
            f.path.search_limit = 0;
            f.leg.path_tolerance = 0.0;
            deploy(w.maps, f, Some(start))?;
        }
        Ok(ok)
    } else {
        let ok = aipath::register(c, w, start, cells, &mut f.path)?;
        if ok {
            if f.path.set_path_type(route_type) {
                f.path.type_bias = 1.0;
            }
            f.path.search_limit = 0;
            f.leg.path_tolerance = 0.0;
        }
        Ok(ok)
    }
}

/// func_0056C080 (OVL2 0x56C080): m_strafe 0; with no planned points (none, not complete, or planning) m_60c 0 and
/// the leg's cell the given one (the invalid one: m_mapLocValid) and ClearLook(AIL_DEPLOY); else the leg from the
/// cell's centre to the path's last point's, flat, its length, done and strafe words cleared. `loc` None is the
/// invalid cell (SetAiMode(3)'s). (lane ai26) CAiMaps::GetCellCenter answers 0 and writes nothing for a cell whose
/// map index is past the maps (GetMapByIndex: the invalid cell's 0x3F), so m_leg_from (and m_leg_to) keep what the
/// last leg left, the y still zeroed -- refused only when no leg was ever set here (the constructor leaves them to
/// the heap). Returns whether the deploying look was cleared (ClearLook(9): only a look of mode 9 is dropped).
pub fn deploy(maps: &AiMaps, f: &mut Follower, loc: Option<Loc>) -> Result<bool, String> {
    f.leg.strafe = 0.0;
    if f.path.points.is_empty() || !f.path.has_points() || f.path.is_planning() {
        f.leg.leg_dot = 0.0;
        return Ok(true);
    }
    let last = f.path.points[f.path.points.len() - 1].loc;
    let a = loc.and_then(|l| maps.cell_center(l));
    let b = maps.cell_center(last);
    if (a.is_none() || b.is_none()) && !f.leg_set {
        return Err("func_0056C080: a centre off the maps (the invalid cell) leaves m_leg_from / m_leg_to as they were -- the constructor's heap: no leg set yet".into());
    }
    if let Some(a) = a {
        f.leg.leg_from = a;
    }
    if let Some(b) = b {
        f.leg.leg_to = b;
    }
    f.leg.leg_to[1] = 0.0;
    f.leg.leg_from[1] = 0.0;
    let (a, b) = (f.leg.leg_from, f.leg.leg_to);
    let d = [b[0] - a[0], 0.0, b[2] - a[2]];
    f.leg.leg_len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    f.leg.leg_done = 0.0;
    f.leg.leg_dot = 0.0;
    f.leg.strafe_time = 0.0;
    f.leg_set = true;
    Ok(false)
}

/// func_005629B0 (OVL2 0x5629B0): the path free -- in none of the planning states 1-3 nor a held 4 (state 4 with
/// points: m_9c, the points vector's second word, is 0 for an empty one -- rec25a's `[fe] S` held word is 0 on every
/// GOTO tick whose SEAL's `p` line shows no points, 1 on every one with points but one taken that frame).
pub fn path_free(p: &aipath::Path) -> bool {
    !(p.state == aipath::COMPLETE && !p.points.is_empty()) && !p.is_planning()
}

/// Lane aibody11: m_route (CAiRouteBytes, CSealCtrlAi + 0x514): a path of its own and its state (AI_ROUTE: 0 none,
/// 1 running -- a plan kept --, 2 planning -- the path was still planning when kept, the caller plans again --, 3 asked
/// to start). The constructor's: an empty path, none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub path: aipath::Path,
    pub state: u8,
}

pub const ROUTE_NONE: u8 = 0;
pub const ROUTE_1: u8 = 1;
pub const ROUTE_2: u8 = 2;
pub const ROUTE_3: u8 = 3;

fn route_map(w: &World, loc: Loc) -> Option<u32> {
    w.maps.map(loc.map).map(|_| loc.map)
}

/// Lane aibody11: func_005558D0 (OVL2 0x5558D0: the script's SIGNAL_2 with m_bit3, the goto's SIGNAL_2) =
/// func_005556A0(ai, &m_path, &m_route) (0x5556A0): the route's path cleared and its state none; then, from the SEAL's
/// m_mapLocValid, while the AI's path plans (states 1-3) the route made of that cell alone (InsertPathLoc(loc, map, 0,
/// true)) and state 2; with the path held (points, state 4) its plan copied (CopyPlan) and the cell put at the end (the
/// next point) and state 1; else none. Answers whether a route was made. m_mapLocValid unknown: refused.
pub fn route_save(w: &World, f: &mut Follower) -> Result<bool, String> {
    let loc = f.here.ok_or("func_005556A0: m_mapLocValid not known")?;
    f.route.path.clear(w)?;
    f.route.state = ROUTE_NONE;
    let map = route_map(w, loc);
    if f.path.is_planning() {
        f.route.path.insert_path_loc_end(loc, map);
        f.route.state = ROUTE_2;
        Ok(true)
    } else if !f.path.points.is_empty() && f.path.state == aipath::COMPLETE {
        f.route.path.copy_plan(&f.path);
        f.route.path.insert_path_loc_end(loc, map);
        f.route.state = ROUTE_1;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Lane aibody11: func_005558A0 (OVL2 0x5558A0: the script's SIGNAL_3 for a live SEAL with m_bit3, the goto's SIGNAL_3)
/// = func_00555420(ai, &m_path, &m_route) (0x555420, its instructions read: the decomp's text is OPEN), the route's
/// state answered. By state: none nothing; 3 to 1; 2 kept; 1 with the route held (points, state 4): its last point
/// (the cell kept at the save) the SEAL's m_mapLocValid (x and y, the map aside) -- the plan copied to the AI's path;
/// else CAiMaps::CanTravelLine(here, last) (the same map only) -- copied, and the cell inserted into the ROUTE (which is
/// cleared next: the game's own order); else state 2 and, from the point before the last back (none for fewer than
/// two), the first a line reaches -- stopping at a point flagged 1 or 2 -- has the points after it popped, state 1,
/// the plan copied and the AI's path smoothed (SmoothPath(false)). A running route's path is cleared either way.
pub fn route_give_back(w: &World, f: &mut Follower) -> Result<u8, String> {
    match f.route.state {
        ROUTE_3 => f.route.state = ROUTE_1,
        ROUTE_1 => {
            if !f.route.path.points.is_empty() && f.route.path.state == aipath::COMPLETE {
                let loc = f.here.ok_or("func_00555420: m_mapLocValid not known")?;
                let n = f.route.path.points.len();
                let last = f.route.path.points[n - 1].loc;
                let travel = |a: Loc, b: Loc| -> bool {
                    a.map == b.map && w.maps.map(a.map).is_some_and(|m| m.can_travel_line(a, b, w.maps.action_offset))
                };
                if last.x == loc.x && last.y == loc.y {
                    f.path.copy_plan(&f.route.path);
                } else if travel(loc, last) {
                    f.path.copy_plan(&f.route.path);
                    let map = route_map(w, loc);
                    f.route.path.insert_path_loc_end(loc, map);
                } else {
                    f.route.state = ROUTE_2;
                    let mut i = 1usize;
                    while i < f.route.path.points.len() {
                        let n = f.route.path.points.len();
                        let p = f.route.path.points[n - i - 1];
                        if p.flags & 3 != 0 {
                            break;
                        }
                        if travel(loc, p.loc) {
                            for _ in 0..i {
                                f.route.path.pop_point();
                            }
                            f.route.state = ROUTE_1;
                            f.path.copy_plan(&f.route.path);
                            f.path.smooth(w, false)?;
                            break;
                        }
                        i += 1;
                    }
                }
            }
            f.route.path.clear(w)?;
        }
        _ => {}
    }
    Ok(f.route.state)
}

/// Lane aibody11: func_00555820(ai, keep) (OVL2 0x555820): the route's path cleared, a route running or planning (1, 2)
/// to 2 (keep) or none.
pub fn route_clear(w: &World, f: &mut Follower, keep: bool) -> Result<(), String> {
    f.route.path.clear(w)?;
    if matches!(f.route.state, ROUTE_1 | ROUTE_2) {
        f.route.state = if keep { ROUTE_2 } else { ROUTE_NONE };
    }
    Ok(())
}

/// What the mode-3 frame reads of the controller beyond the [`Follower`].
pub struct In<'a> {
    /// the state stack's top kind and its kinds (func_00556370's; GetJumpFlag's kind for the ramp)
    pub top: i32,
    pub stack: &'a [i32],
    /// m_aware's value (the turn's band: ai_turn_max)
    pub aware: f32,
    /// the look mode is AIL_DEPLOY (9): the ramp's scale and the turn's band read it
    pub look9: bool,
    /// m_restrained (the line walk's recovery push)
    pub restrained: bool,
    /// (lane n49) the controller's goal (m_goal_type, m_goal_pos_valid, m_goal_dir_valid, m_goal_dir): PathFollowTick's
    /// turn arm (`turn && m_goal_dir_valid`: PullAlong / PullAcross toward the goal's facing) and its turn test read it.
    /// cb-shoot-3's SEAL 6 at 1512, a TARGET with its goal direction set: the record's throttle 1 PullAcross's (0.0234),
    /// ours 0 with the leg's goal words never written. None: the leg's own (the follow's callers)
    pub goal: Option<crate::goal::Goal>,
    /// data_0066AFE8: the world's vehicles (entities of type 4) as able2's OnMissionStart counted them; `None` not
    /// known. With none, func_0056A760 answers CEntity::invalidId at once (the line walk's soil-3 cells meet nothing);
    /// with some it walks the SEAL's target list (not computed: refused there)
    pub vehicles: Option<usize>,
    /// lane ai27: the game's rand() for func_005698A0's side step pick (Strafes: m_aibit3 -- the rush's), None: refused
    pub rand: Option<&'a dyn Fn() -> i32>,
    /// (lane aibody15) the occupied cells (the line walk's met test, func_00569AA0's), None: CreepTick's line walk refused
    pub occupied: Option<&'a dyn Fn(crate::aimap::Loc) -> bool>,
    /// (lane aibody24) PreTick's Navy arm (seal_ai.cpp 7494): IsNavySeal under PURSUE or TARGET with func_005FD3E0(the
    /// player) false -- `follow` and `walk` false: mode 3 creeps (CreepTick(dT, false)) instead of PathFollowTick, modes
    /// 1 and 4 creep without the walk
    pub still: bool,
}

/// What a frame left beyond the body's [`Out`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct After {
    /// PathFollowTick ran out of points: SetAiMode(1) asked
    pub mode1: bool,
    /// a func_0056C080 dropped the deploying look (ClearLook(9))
    pub look9_cleared: bool,
    /// the alert's tick answered true (mode 4's creep in place of the path)
    pub alerted: bool,
}

fn trace() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("AG_TRACE").is_some())
}

/// The ramp (func_0056C550) and PostTick's delayed stance -- the frame's end, every mode's.
fn finish(c: &followai::Consts, maps: &AiMaps, f: &mut Follower, body: &Body, al: &AlertIn, i: &In, mode: u8, goal: [f32; 3], fudge_m: [f32; 3], fudge_w: [f32; 3], dt: f32) -> Result<Out, String> {
    f.thg = goal;
    let a = crate::ai::ApproachIn { mode, state: i.top, look_mode: if i.look9 { 9 } else { 0 }, thr: f.thr, goal, thr3: f.thr[3] };
    f.thr = crate::ai::approach(c.ai, &a, dt);
    // PostTick: m_stance from the body's state, the asked stance once m_280 runs out (DoSetStance)
    f.stance = match body.state {
        0..=2 => body.state,
        _ => f.stance,
    };
    let here = f.here.ok_or("the SEAL's cell (m_mapLocValid) never found")?;
    let mut stance = None;
    if f.stance != f.asked && f.asked != -1 {
        f.m280 -= dt;
        if f.m280 < 0.0 {
            let mut s = f.asked;
            if s == 2 && !followai::prone_room(maps, here, al)? {
                s = 1;
            }
            f.m280 = 0.0;
            f.stance = s;
            f.asked = -1;
            stance = Some(s);
        }
    }
    // (lane n46) CSealCtrlAi::Tick's head wipes the pushed fudge outside mode 5 (`followai::tick_fudge`)
    Ok(Out { thr: f.thr, stance, step: 0, fudge_m: followai::tick_fudge(mode, fudge_m), fudge_w })
}

/// CSealCtrl::CreepTick(dT, walk) as the controller's goal has it: none, StopThrottles(false) (the goals zero);
/// a goal point, the creep's pulls. Returns the goals.
fn creep_goal(c: &followai::Consts, f: &mut Follower, body: &Body, i: &In, mode: u8, walk: bool, dt: f32) -> [f32; 3] {
    let face = [-body.row2[0], -body.row2[2]];
    match f.goal {
        None => {
            f.thr = [0.0; 4];
            [0.0; 3]
        }
        Some((gp, tol)) => {
            let ci = crate::ai::CreepIn {
                pos_valid: true,
                dir_valid: false,
                goal_pos: gp,
                goal_dir: [0.0; 3],
                tolerance: tol,
                speed: f.speed,
                pos: body.pos,
                face,
                thr: [f.thr[0], f.thr[1]],
                walk,
                mode,
                alert: i.aware,
                look_mode: if i.look9 { 9 } else { 0 },
                navy_seal: false,
            };
            let o = crate::ai::creep(c.ai, &ci, dt);
            if !o.pos_valid {
                f.goal = None;
            }
            o.goal.unwrap_or(f.thg)
        }
    }
}

/// CSealCtrlAi::PreTick's mode-3 frame for an AI that is not a Navy SEAL: the planner's tick for its queued route
/// (the scheduler's task between this AI's frames), func_00556370, then PathFollowTick -- or, alerted, mode 4's
/// CreepTick(dT, false) -- the ramp, PostTick's stance. `occupied`: the map's occupied cells.
#[allow(clippy::too_many_arguments)]
pub fn mode3(
    c: &followai::Consts,
    maps: &AiMaps,
    f: &mut Follower,
    body: &Body,
    occupied: &dyn Fn(Loc) -> bool,
    plan_occupied: &dyn Fn(Loc) -> bool,
    al: &AlertIn,
    i: &In,
    ctl_goal: Option<&mut crate::goal::Goal>,
    dt: f32,
) -> Result<(Out, After), String> {
    // (lane n50) CSealCtrlAi::CreepTick reads the controller's m_goal: with no point of the walk's own, its arms creep on
    // the controller's goal (ScanTick's SetGoalDir(1): sn5-meet6B 1732, SEAL 4's route still planning -- `g ... thg 0 0
    // 0.36`, the turn). Control N69_CREEP_POINT_ONLY=1 (delete at merge): the walk's point alone
    let mut ctl_goal = ctl_goal.filter(|_| std::env::var_os("N69_CREEP_POINT_ONLY").is_none());
    let mut creep = |f: &mut Follower, mode: u8, walk: bool| -> Result<[f32; 3], String> {
        match ctl_goal.as_deref_mut() {
            Some(g) if f.goal.is_none() => Ok(creep_ctl_walk(c, maps, f, g, body, i, mode, walk, dt)?.0),
            Some(g) if g.pos_valid || g.dir_valid => {
                Err("mode 3's CreepTick: the controller's goal and the walk's point at once (one m_goal in the game: not merged here)".into())
            }
            _ => Ok(creep_goal(c, f, body, i, mode, walk, dt)),
        }
    };
    if let Some(l) = maps.location(body.pos) {
        f.here = Some(l);
    }
    let here = f.here.ok_or("the SEAL's cell (m_mapLocValid) never found")?;
    // (lane n50) the planner's task ran at the last frame's end: the occupied cells as they stood then (`plan_occupied`)
    aipath::tick_planner_task(c.plan, &World { maps, occupied: plan_occupied }, &mut f.path).map_err(|e| format!("the planner: {e}"))?;
    let mut after = After::default();
    let mut fudge = [0.0f32; 3];
    let (alert_r, _collide, fudge_w, deploy_cleared) = followai::alert_tick(c, maps, f, body, al, Some((i.top, i.stack)), dt)?;
    if deploy_cleared && i.look9 {
        return Err("FollowRouteBack's ClearLook(AIL_DEPLOY) on a deploying look: SetDefaultLookParams' draws not carried here".into());
    }
    let goal;
    if alert_r {
        // mode 4: CreepTick(dT, walk = false)
        after.alerted = true;
        goal = creep(f, 4, false)?;
    } else if i.still {
        // (lane aibody24) the Navy arm's follow false: CreepTick(dT, walk = false) in mode 3
        goal = creep(f, 3, false)?;
    } else if f.path.is_planning() {
        // PathFollowTick on a plan under way: StopThrottles(false), CreepTick(dT, true)
        f.thr = [0.0; 4];
        goal = creep(f, 3, true)?;
    } else {
        let face = [-body.row2[0], -body.row2[2]];
        let tail: Vec<(u32, u8, u8)> = f.path.points.iter().rev().map(|p| (p.loc.word(), p.width as u8, p.flags as u8)).collect();
        let mut leg = f.leg.clone();
        leg.pos = body.pos;
        leg.face = face;
        leg.speed = f.speed;
        leg.thr = [f.thr[0], f.thr[1]];
        leg.stance = f.stance;
        leg.body_state = body.state;
        leg.mode = 3;
        if let Some(g) = i.goal {
            leg.goal_type = g.kind;
            leg.pos_valid = g.pos_valid;
            leg.dir_valid = g.dir_valid;
            leg.goal_dir = g.dir;
        }
        leg.bits = (if f.bit2.ok_or("PathFollowTick: m_aibit2 not known")? { 4 } else { 0 }) | (if f.bit3 { 8 } else { 0 });
        leg.alert = i.aware;
        leg.look_mode = if i.look9 { 9 } else { 0 };
        let map0 = maps.map(here.map).ok_or("the SEAL's map")?;
        // (lane ai8) the walk's cell index is the layer's (the runs'), not y * nx + x
        let occ = |k: usize| -> bool { map0.loc_of_index(k).is_some_and(occupied) };
        // func_0056A760 with no vehicle in the world: CEntity::invalidId for every soil-3 cell the walk asks (the line walk
        // reaches 30 units: far fewer cells than these)
        let noveh = std::cell::RefCell::new(std::collections::VecDeque::from(vec![u32::MAX; if i.vehicles == Some(0) { 256 } else { 0 }]));
        let live = std::cell::RefCell::new(crate::ai::LiveAlert { a: f.alert, mode: 3, clock: al.clock, k: al.k, me: al.me, at_cell: al.at_cell });
        let t = crate::ai::TickIn {
            leg,
            path_len: tail.len(),
            tail,
            here,
            map_loc: Some(here),
            restrained: Some(i.restrained),
            alert_rec: None,
            ai_state: i.top,
            body_state: body.state,
            top_state: body.top_state,
            top_anim: body.top_anim,
            ladder_anims: c.ladder_anims,
            maps,
            occupied: &occ,
            vehicles: (i.vehicles == Some(0)).then_some(&noveh),
            ai_present: true,
            alert: None,
            dt,
            neg_last_refused: false,
            live: Some(&live),
        };
        let snap = live.borrow().a.clone();
        let mut pft = crate::ai::path_follow_tick(c.ai, &t, dt);
        // (lane ai27) func_005698A0's pick drawn when the walk asks it (the walk read nothing else of the stream: run
        // again from the same words with the pick)
        if let (Err(e), Some(r)) = (&pft, i.rand)
            && *e == crate::ai::STRAFE_PICK
        {
            live.borrow_mut().a = snap;
            let mut t2 = t;
            t2.leg.strafe_pick = Some(strafe_pick(c.ai, t2.leg.strafe, &mut || r()));
            pft = crate::ai::path_follow_tick(c.ai, &t2, dt);
        }
        f.alert = live.borrow().a;
        match pft.map_err(|e| format!("PathFollowTick: {e} (at {here:?}, pos {:?})", body.pos))? {
            crate::ai::TickOut::Leg { out, popped, leg } => {
                for _ in 0..popped {
                    f.path.pop_point();
                }
                if let Some((from, to, len)) = leg {
                    f.leg.leg_from = from;
                    f.leg.leg_to = to;
                    f.leg.leg_len = len;
                    f.leg_set = true;
                }
                if let Some(p) = out.push {
                    fudge[0] += p;
                }
                f.leg.leg_dot = out.leg_dot;
                f.leg.leg_done = out.leg_done;
                f.leg.strafe_time = out.strafe_time;
                f.leg.strafe = out.strafe;
                goal = out.thg;
            }
            crate::ai::TickOut::Stop { keep, mode1, popped, walked } => {
                for _ in 0..popped {
                    f.path.pop_point();
                }
                if crate::ai::StopLeg::apply(walked, &mut f.leg) {
                    f.leg_set = true;
                }
                if !keep {
                    f.thr = [0.0; 4];
                }
                if mode1 {
                    // no points: func_0056C080(here), StopThrottles(false), SetAiMode(1) (the caller's)
                    after.look9_cleared = deploy(maps, f, Some(here))?;
                    f.thr = [0.0; 4];
                    after.mode1 = true;
                }
                goal = [0.0; 3];
            }
        }
    }
    if trace() {
        eprintln!("[ag] {} mode3: here {here:?} path {} state {} goal {goal:?} thr {:?} alerted {} pos {:?} leg {:?} -> {:?} tol {}", al.me, f.path.points.len(), f.path.state, f.thr, after.alerted, body.pos, f.leg.leg_from, f.leg.leg_to, f.leg.path_tolerance);
    }
    let out = finish(c, maps, f, body, al, i, if after.alerted { 4 } else { 3 }, goal, fudge, fudge_w.unwrap_or([0.0; 3]), dt)?;
    Ok((out, after))
}

/// CSealCtrlAi::PreTick's mode-1 frame (func_00567690 then the ramp): with no own target valid and no ACTION state the
/// glance's countdown m_3fc runs down -- its expiry (the guarded Rfloat(10, 5)'s draw and SetLookDirW(AIL_NORMAL,
/// func_00559580's direction) under the look mode) refuses: the look mode is not computed --; then CreepTick(dT,
/// walk). `target`: CAiTarget valid (func_0060A850). Returns the throttles' out.
#[allow(clippy::too_many_arguments)]
pub fn mode1(
    c: &followai::Consts,
    maps: &AiMaps,
    f: &mut Follower,
    m_3fc: &mut f32,
    target: bool,
    body: &Body,
    al: &AlertIn,
    i: &In,
    dt: f32,
    glance: &mut dyn FnMut(Option<crate::aimap::Loc>) -> Result<(), String>,
    ctl_goal: Option<&mut crate::goal::Goal>,
) -> Result<Out, String> {
    if let Some(l) = maps.location(body.pos) {
        f.here = Some(l);
    }
    let (alert_r, _collide, fudge_w, deploy_cleared) = followai::alert_tick(c, maps, f, body, al, Some((i.top, i.stack)), dt)?;
    if deploy_cleared && i.look9 {
        return Err("FollowRouteBack's ClearLook(AIL_DEPLOY) on a deploying look: SetDefaultLookParams' draws not carried here".into());
    }
    let mode = if alert_r { 4 } else { 1 };
    if !alert_r {
        if !target && i.top != crate::stack::ACTION {
            *m_3fc -= dt;
            if *m_3fc < 0.0 {
                // (lane ai28) `m_3fc = s_wait` (the static Rfloat(10, 5), one draw), then the glance --
                // with no look of a higher mode, SetLookDirW(AIL_NORMAL, func_00559580(&m_mapLocValid, 0, 0x40000, 0, 20,
                // 0)) and on its answer ModifyLookFlags(1, 2): the host's, on the controller's carried look
                let draw = i.rand.ok_or("func_00567690: s_wait's draw (the game's stream not given)")?;
                // (lane ai6) seal_ai.cpp's Rfloat(min, range) keeps the range as given and answers m_min + m_range * r:
                // 10 to 15 s, not 10 less up to 5 (the Informant's glances at corpseC 447 / cb-die-1 606 as the records')
                let r = 4.656_613e-10f32 * draw() as f32;
                *m_3fc = 10.0 + 5.0 * r;
                glance(f.here)?;
            }
        } else {
            *m_3fc = 0.0;
        }
    }
    // (lane ai28) the controller's own goal (ScanTick's SetGoalDir(1) after a glance or a look with flag 1): CreepTick
    // on it when the walk holds no point of its own; both at once refused (which kind wins is the goal's, one word here)
    let goal = match ctl_goal {
        Some(g) if g.pos_valid || g.dir_valid => {
            if f.goal.is_some() {
                return Err("func_00567690's CreepTick: the controller's goal (ScanTick's SetGoalDir(1)) and the walk's point at once (one m_goal in the game: not merged here)".into());
            }
            creep_ctl(c, f, g, body, i, mode, !alert_r && !i.still, false, dt)?.0
        }
        _ => creep_goal(c, f, body, i, mode, !alert_r && !i.still, dt),
    };
    finish(c, maps, f, body, al, i, mode, goal, [0.0; 3], fudge_w.unwrap_or([0.0; 3]), dt)
}

/// Lane ai22: CSealCtrlAi::PreTick's mode-4 frame for an enemy (the target state's: CAiSTarget::OnSignal(0)'s
/// SetAiMode(4)): func_00556370 (`alert_tick`: alerted, `walk` false), then CSealCtrlAi::CreepTick(dT, walk) on the
/// CONTROLLER's goal (`goal`: [`crate::aitask::Ctl::goal`] -- AttackTick's SetGoalDir(4) the writer live): none valid,
/// StopThrottles(false); a goal point with `walk` -- func_0056A130's line walk (not written: refused) --; else
/// CSealCtrl::CreepTick (`crate::ai::creep`), the goal's valid bits as it leaves them, and with none left SetAiMode(1)
/// (answered: the caller's, its top test) and ClearGoal(kind); the ramp and PostTick's stance (`finish`). Returns the
/// out and whether SetAiMode(1) was asked.
#[allow(clippy::too_many_arguments)]
pub fn mode4(c: &followai::Consts, maps: &AiMaps, f: &mut Follower, goal: &mut crate::goal::Goal, body: &Body, al: &AlertIn, i: &In, dt: f32, new_mode: &mut dyn FnMut(&mut crate::goal::Goal) -> Option<u8>) -> Result<(Out, bool), String> {
    if let Some(l) = maps.location(body.pos) {
        f.here = Some(l);
    }
    let (alert_r, _collide, fudge_w, deploy_cleared) = followai::alert_tick(c, maps, f, body, al, Some((i.top, i.stack)), dt)?;
    if deploy_cleared && i.look9 {
        return Err("FollowRouteBack's ClearLook(AIL_DEPLOY) on a deploying look: SetDefaultLookParams' draws not carried here".into());
    }
    let walk = !alert_r && !i.still;
    let (thg, mode1) = creep_ctl_walk(c, maps, f, goal, body, i, 4, walk, dt)?;
    // (n50 WIP 38) CreepTick's SetAiMode(1) runs BEFORE func_0056C550's ramp: entering mode 1 (or 6) RestThrottles the
    // goals CSealCtrl::CreepTick just set, and the ramp's gain is the NEW mode's (`data_006500A0[m_3f4]`). The caller
    // runs SetAiMode (`new_mode`: the mode it left, None for a refusal) between the two.
    let (mode, thg) = if mode1 && std::env::var_os("N50_MODE1_THR_LATE").is_none() {
        match new_mode(goal) {
            Some(m) if m != 4 => (m, [0.0; 3]),
            Some(_) => (4, thg),
            None => return Err("CSealCtrlAi::CreepTick's SetAiMode(1): refused by the controller".into()),
        }
    } else {
        (4, thg)
    };
    let out = finish(c, maps, f, body, al, i, mode, thg, [0.0; 3], fudge_w.unwrap_or([0.0; 3]), dt)?;
    Ok((out, mode1))
}

/// (lane ai1) CSealCtrlAi::PreTick's mode-2 frame (seal_ai.cpp's dispatch: the hold -- CTHold::Begin's SetAiMode(2),
/// ai::HOLD with a wait): func_00556370 (`alert_tick`) first; alerted, mode 4's CreepTick(dT, false) on the controller's
/// goal; else CreepTick(dT, false) only for a goal of kind 1 with a valid part (`m_goal_type == 1`: ScanTick's
/// SetGoalDir(1) -- Roadwatch1's turn, cb-shoot-3 frame 37), any other the throttle goals left as they were; then
/// func_0056A760(this, 0, true) (no point: unread here, as mode 1's) and the ramp. CreepTick's SetAiMode(1) asks
/// `m_3f4 == 4`, the stored mode (2): never here. The walk's own point with a controller goal: refused (one m_goal).
pub fn mode2(c: &followai::Consts, maps: &AiMaps, f: &mut Follower, goal: &mut crate::goal::Goal, body: &Body, al: &AlertIn, i: &In, dt: f32) -> Result<Out, String> {
    if let Some(l) = maps.location(body.pos) {
        f.here = Some(l);
    }
    let (alert_r, _collide, fudge_w, deploy_cleared) = followai::alert_tick(c, maps, f, body, al, Some((i.top, i.stack)), dt)?;
    if deploy_cleared && i.look9 {
        return Err("FollowRouteBack's ClearLook(AIL_DEPLOY) on a deploying look: SetDefaultLookParams' draws not carried here".into());
    }
    if f.goal.is_some() && (goal.pos_valid || goal.dir_valid) {
        return Err("the mode-2 CreepTick: the controller's goal and the walk's point at once (one m_goal in the game: not merged here)".into());
    }
    let mode = if alert_r { 4 } else { 2 };
    let thg = if alert_r {
        creep_ctl(c, f, goal, body, i, 4, false, true, dt)?.0
    } else if goal.kind == 1 && (goal.pos_valid || goal.dir_valid) {
        creep_ctl(c, f, goal, body, i, 2, false, true, dt)?.0
    } else {
        f.thg
    };
    finish(c, maps, f, body, al, i, mode, thg, [0.0; 3], fudge_w.unwrap_or([0.0; 3]), dt)
}

/// (lane aibody15) CSealCtrlAi::CreepTick's line walk first (seal_ai.cpp 0x567350): asked to walk, with a goal point and a
/// goal kind other than GOAL_RECOVER (6), func_0056A130(ai, the point's cell, &w, 7.5) -- the point off the maps or the walk
/// blocked or meeting someone drops the walk and the goal point (mode 4: not 7) -- then [`creep_ctl`].
#[allow(clippy::too_many_arguments)]
fn creep_ctl_walk(c: &followai::Consts, maps: &AiMaps, f: &mut Follower, goal: &mut crate::goal::Goal, body: &Body, i: &In, mode: u8, mut walk: bool, dt: f32) -> Result<([f32; 3], bool), String> {
    if (goal.pos_valid || goal.dir_valid) && walk && goal.pos_valid && goal.kind != 6 {
        let occupied = i.occupied.ok_or("CSealCtrlAi::CreepTick's line walk: the occupied cells not given")?;
        let here = f.here.ok_or("CSealCtrlAi::CreepTick's line walk: m_mapLocValid never found")?;
        let ok = match maps.location(goal.pos) {
            None => false,
            Some(to) => followai::line_walk(c, maps, f, body, [-body.row2[0], -body.row2[2]], here, occupied, to, i.top, i.vehicles, dt)?,
        };
        if !ok {
            walk = false;
            goal.pos_valid = false;
        }
    }
    creep_ctl(c, f, goal, body, i, mode, walk, true, dt)
}

/// CSealCtrlAi::CreepTick(dT, walk) on the controller's goal (lane ai22's mode-4 body; lane ai28 mode 1's too): none
/// valid, StopThrottles(false); a point with `walk` refused (the line walk); else CSealCtrl::CreepTick and with no valid
/// part left ClearGoal (and SetAiMode(1) asked: the second answer).
#[allow(clippy::too_many_arguments)]
fn creep_ctl(c: &followai::Consts, f: &mut Follower, goal: &mut crate::goal::Goal, body: &Body, i: &In, mode: u8, walk: bool, walked: bool, dt: f32) -> Result<([f32; 3], bool), String> {
    let mut mode1 = false;
    let thg = if !goal.pos_valid && !goal.dir_valid {
        // StopThrottles(false)
        f.thr = [0.0; 4];
        [0.0; 3]
    } else {
        if !walked && walk && goal.pos_valid && goal.kind != 6 {
            return Err("CSealCtrlAi::CreepTick: a goal point with walk (func_0056A130's line walk, 7.5) not written".into());
        }
        let ci = crate::ai::CreepIn {
            pos_valid: goal.pos_valid,
            dir_valid: goal.dir_valid,
            goal_pos: goal.pos,
            goal_dir: goal.dir,
            tolerance: goal.tolerance,
            speed: f.speed,
            pos: body.pos,
            face: [-body.row2[0], -body.row2[2]],
            thr: [f.thr[0], f.thr[1]],
            walk,
            mode,
            alert: i.aware,
            look_mode: if i.look9 { 9 } else { 0 },
            // (lane aibody21) IsNavySeal: the leg's 0x264 bit 2 (a Navy SEAL's mode-4 frame under the shot-at state)
            navy_seal: f.leg.bits & 2 != 0,
        };
        let o = crate::ai::creep(c.ai, &ci, dt);
        goal.pos_valid = o.pos_valid;
        goal.dir_valid = o.dir_valid;
        if !goal.pos_valid && !goal.dir_valid {
            mode1 = true;
            let k = goal.kind;
            crate::goal::clear_goal(goal, k);
        }
        o.goal.unwrap_or(f.thg)
    };
    Ok((thg, mode1))
}

/// Lane ai27: func_005698A0's pick past its two tests (seal_ai.cpp): none set -- data_00650198 either way by
/// Chance(0.5) (-1 on the chance); else Chance(0.5) none, or the other side by RandRange(lo, hi) = Rfloat(lo, hi - lo)
/// (its range `(hi - lo) - lo`, as the source has it).
pub fn strafe_pick(c: &crate::ai::Consts, strafe: f32, rand: &mut dyn FnMut() -> i32) -> f32 {
    let mut chance = |p: f32| 4.656_613e-10_f32 * rand() as f32 <= p;
    if strafe == 0.0 {
        c.strafe_hi * if chance(0.5) { -1.0 } else { 1.0 }
    } else {
        let side = if strafe >= 0.0 { 1.0f32 } else { -1.0 };
        if chance(0.5) {
            0.0
        } else {
            // (lane n50) RandRange(lo, hi) is seal_ai.cpp's Rfloat(lo, hi - lo): that file's Rfloat is (min, RANGE), so
            // lo + (hi - lo) r -- read as zkit.h's (min, max) the range was (hi - lo) - lo, 0 for the disc's 10 and 20:
            // every random side step came out 10 (sn5-meet6B 3049: SEAL 23 at 6.4 off its leg, the record's pull still
            // saturated). Control N79_STRAFE_MINMAX=1 (delete at merge)
            let range = if std::env::var_os("N79_STRAFE_MINMAX").is_some() { (c.strafe_hi - c.strafe_lo) - c.strafe_lo } else { c.strafe_hi - c.strafe_lo };
            let r = 4.656_613e-10_f32 * rand() as f32;
            -side * (c.strafe_lo + range * r)
        }
    }
}
