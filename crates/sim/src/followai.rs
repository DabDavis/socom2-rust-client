//! Lane ai9: a Navy SEAL following the player with no record -- its controller's frame as far as written:
//! the planner's tick for its queued route (`crate::aipath::tick_planner`: in every record the answer is there
//! the next frame), CSealCtrlAi::PreTick's follow dispatch (func_005FAE70: MasterSees, then PathFollowTick --
//! `crate::ai::path_follow_tick` -- or the creep's stop) and the throttles' ramp (`crate::ai::approach`),
//! CAiSFollow::Tick (`crate::followtick::front` then `steps`, StanceCheck), and PostTick's delayed stance
//! (DoSetStance once m_280 runs out). The body is the caller's (`crate::play::Player` fed `Input::ai`).
//!
//! Taken as the creation leaves them and nothing here writes (each the value every follower's first `p`
//! line of the eight meets shows, and no writer on the follow's path): the look mode 0, the stack word ss 2,
//! the goal none, data_0066B200 / data_0066B1E8 0, m_restrained false. Not computed, so refused where read:
//! the alert record's level (m_stamp: the line walk's raise refuses before it would rise; the sense's raises
//! are lane sense's) is taken 0 -- said in the refusal list, a stand-in until the perception runs record-free.

use crate::aimap::{AiMaps, Loc};
use crate::aipath::{self, Path};
use crate::followtick::{self, State};

/// The controller's words the follow's frame carries (CSealCtrlAi's, a Navy SEAL in mode 6).
#[derive(Clone, Debug)]
pub struct Follower {
    pub st: State,
    pub path: Path,
    pub leg: crate::ai::LegIn,
    pub thr: [f32; 4],
    pub thg: [f32; 3],
    /// m_speed (func_00570F90's)
    pub speed: f32,
    /// m_stance, m_stance_asked, m_280
    pub stance: i32,
    pub asked: i32,
    pub m280: f32,
    /// (lane rand1) PostTick's DoSetStance (m_280 run out): the body's desired state it sets is read by the NEXT frame's
    /// body tick (PostTickAll after this frame's TickAll) -- handed out on the next frame's Out (cb-die-1: SEALs 3-5's
    /// crouch at 61/65/69, the PostTick at 60/64/68)
    pub posttick_stance: Option<i32>,
    /// (lane n50) PostTick's stance step not yet run: it reads the body's m_state as the body's PreTick (UpdateStance,
    /// refusals included) and Tick left it, so it runs after the body's frame (`post_tick_stance`), not inside `frame`
    pub post_due: Option<PostDue>,
    /// m_aibit2 where known (SetAiBit2 under GetAiAware() >= 2: the alertness not computed -- a write of true
    /// makes it unknown, a write of false leaves it false either way)
    pub bit2: Option<bool>,
    /// lane ai27: m_aibit3 (the strafe's: Strafes), set only by the rush's step 1 here
    pub bit3: bool,
    /// SetHideLook ran with its look not computed (m_6c bit 1 then unknown)
    pub look_unknown: bool,
    /// m_mapLocValid (the last cell found)
    pub here: Option<Loc>,
    /// lane ai10: the controller's goal (SetGoalPos(GOAL 3, the hide cell, 5.0) the only writer here: the goal
    /// point and its tolerance while valid); none at the creation
    pub goal: Option<([f32; 3], f32)>,
    /// lane ai10: the squad as GetMyLookDir reads it (the caller's: CreateSinglePlayerUnits')
    pub unit: Option<crate::hide::UnitLook>,
    /// lane ai10: the hide look SetHideLook set last (SetLookDirW(AIL_NORMAL, the map direction)) -- kept, not
    /// applied: the look's scan and turn are not driven here (the look mode taken 0)
    pub look: Option<u32>,
    /// lane ai10: the state stack's m_timer (0 at the push, the Tick's dT added after each running Tick)
    pub timer: f32,
    /// lane ai10: SetDoAiMapCollide(hide) -- func_005FAE70's last answer
    pub collide: bool,
    /// lane ai11: the alert record (m_stamp, CAlertLevel): the creation's zeros (every follower's first `L` line
    /// of the meets: time, amount, level, m_c, m_10 0; its mode and cell words are the allocator's, read only
    /// after a raise writes them)
    pub alert: crate::alert::Alert,
    /// lane aigoto2: IsNavySeal (m_navyseal): a Navy SEAL's follow (FreeNavySeal's cell kinds, the near test,
    /// GetDuckStance, StanceCheck's crouch) or an enemy's behind an AI master (Road2 behind Road1)
    pub navy: bool,
    /// lane ai26: m_leg_from / m_leg_to written by this side (a leg set): CSealCtrlAi's constructor leaves them to the
    /// heap, and func_0056C080's GetCellCenter off the maps (the invalid cell) leaves them as they were
    pub leg_set: bool,
    /// lane aibody11: m_route (CSealCtrlAi 0x514: a path and its state byte at 0xA8) -- the path kept over a covering
    /// state by func_005558D0 and given back by func_005558A0 ([`crate::gotoai::route_save`] / `route_give_back`)
    pub route: crate::gotoai::Route,
    /// (lane n47) func_00556370's PushAiState(AI_STATE_AVOID, 0) took this frame (CanPushAiState the caller's,
    /// [`AlertIn::can_push_avoid`]): the SEAL stepped away from, by id -- the caller's to finish (the stack's push, the follow's
    /// SIGNAL_2 saves, CAiSAvoid::Begin and its first Tick: mzfree's)
    pub avoid_pushed: Option<u32>,
}

/// Lane ai12: a SEAL the alert names, as func_00556370 and func_00557190 read it: m_posW, m_velW,
/// m_mapLocValid's word, whether its controller is the player's (IsPlayer) or an AI's (IsAi), and its controller's
/// m_throttle[0] as this frame left it (the followers tick in the entity order: an earlier one's is this frame's).
#[derive(Clone, Copy, Debug)]
pub struct WhoIs {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub loc: u32,
    pub player: bool,
    pub ai: bool,
    pub thr0: f32,
}

/// Lane ai11: what the alert's tick and raise read beyond the follower: the game clock (theMission's m_timer as
/// this frame runs), the AI's InGroup (None: not computed -- refused), the follower's own id (nonzero), the SEAL
/// a met cell holds (func_00569AA0 with ShouldAvoid's answer, [`crate::ai::LiveAlert::at_cell`]) and the cause's
/// fields by id (`[ai] L`'s `w`: m_velW and m_mapLocValid -- a SEAL, alive: no death in the free loop).
pub struct AlertIn<'a> {
    pub clock: f32,
    pub group: Option<bool>,
    pub me: u32,
    #[allow(clippy::type_complexity)]
    pub at_cell: &'a dyn Fn(Loc) -> Result<Option<(u32, u32, bool)>, &'static str>,
    pub who: &'a dyn Fn(u32) -> Option<WhoIs>,
    pub tick: &'a crate::tick::TickConsts,
    pub k: &'a crate::alert::Consts,
    /// lane ai11: the state stack's m_10 (the kinds on it, a bit each: func_00562C80's kind-27 test)
    pub stack_m10: Option<u32>,
    /// lane ai11: whether the AI's target (CAiTarget, m_67c) is valid and seen (func_0060A850 && flags 0x200) --
    /// func_00562C80's exposure test; None not computed (refused where read)
    pub target_seen: Option<bool>,
    /// lane aigoto2: data_0066AFE8, the world's vehicles as able2's OnMissionStart counted them (gotoai's `In::vehicles`):
    /// with none, func_0056A760 answers CEntity::invalidId on every soil-3 cell; `None` not known (refused there)
    pub vehicles: Option<usize>,
    /// (lane n47) CanPushAiState(AI_STATE_AVOID, 0) on the controller's stack, asked only when func_00556370 pushes;
    /// None: the push refused as before (the caller keeps no stack)
    #[allow(clippy::type_complexity)]
    pub can_push_avoid: Option<&'a dyn Fn() -> Result<bool, &'static str>>,
}

impl Follower {
    /// The follow pushed (SIGNAL_0) on a fresh controller: `off` its formation offset.
    pub fn new(off: [i32; 2]) -> Follower {
        let leg = crate::ai::LegIn { mode: 6, ss: 2, bits: 2, speed: 1.0, ..Default::default() };
        Follower {
            st: State::pushed(off, 15.0),
            path: Path::default(),
            leg,
            thr: [0.0; 4],
            thg: [0.0; 3],
            speed: 1.0,
            stance: 0,
            asked: 0,
            m280: 0.0,
            posttick_stance: None,
            post_due: None,
            bit2: Some(false),
            bit3: false,
            here: None,
            look_unknown: false,
            goal: None,
            unit: None,
            look: None,
            timer: 0.0,
            collide: false,
            alert: crate::alert::Alert::default(),
            navy: true,
            leg_set: false,
            route: Default::default(),
            avoid_pushed: None,
        }
    }
}

/// The follower's body as the frame finds it, and the master's.
#[derive(Clone, Debug)]
pub struct Body {
    pub pos: [f32; 3],
    /// m_velW (lane ai11: ShouldAvoid's and the alert tick's is_moving)
    pub vel: [f32; 3],
    pub row2: [f32; 3],
    /// m_state (stand 0, crouch 1, prone 2, ...), the top blend's state and anim type
    pub state: i32,
    pub top_state: i32,
    pub top_anim: i32,
    /// (lane aibody12) m_desiredStance (the peek side) as the body's last tick left it; None where the host has none
    pub desired_stance: Option<i32>,
}

pub struct Master {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub row2: [f32; 3],
    pub fdir: [f32; 3],
    pub loc: Loc,
    pub state: i32,
    pub weapon_state: i32,
    /// GetMaxZMotion's forward speed for its state (None: prone or another not read)
    pub max_fwd: Option<f32>,
    /// lane aigoto2: IsPlayer (else an AI SEAL: MasterSees answers true, StanceCheck's and step 4's player arms
    /// skipped), its controller's m_speed (the steps' throttle floor: the player's the constructor's 1.0, an AI's
    /// func_00570F90's) and, for an AI master, whether its top state is a HOLD (SetHideLook's arm; None not known)
    pub player: bool,
    pub ctl_speed: Option<f32>,
    pub hold: Option<bool>,
}

pub struct Consts<'a> {
    pub front: &'a followtick::Consts,
    pub steps: &'a followtick::StepConsts,
    pub plan: &'a aipath::Consts,
    pub ai: &'a crate::ai::Consts,
    pub follow: &'a crate::follow::Consts,
    pub ladder_anims: [i32; 3],
    pub hide: &'a crate::hide::Consts,
}

/// What the frame leaves for the body: the throttles and the stance asked of it (DoSetStance's state).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub thr: [f32; 4],
    pub stance: Option<i32>,
    pub step: u32,
    /// lane ai10: the controller's m_fudge_velM for the body's ComputeNextPosition -- m_78c (CSealCtrlAi::Tick's
    /// decayed fudge: no SetFudgeVelW written on the follow's path, so 0) plus PathFollowTick's push onto the leg
    /// in x
    pub fudge_m: [f32; 3],
    /// lane ai12: the controller's m_fudge_velW for ComputeNextPosition (CSealCtrlAi::Tick's m_780 -- zero: no
    /// writer of m_780 on the follow's path -- or func_00557190's SetFudgeVelW, added to m_next_velw and zeroed)
    pub fudge_w: [f32; 3],
}

struct Ops<'a, 'w> {
    path: &'a mut Path,
    w: &'a aipath::World<'w>,
    c: &'a aipath::Consts,
    snake: &'a crate::snake::Snake,
    here: Loc,
    hide: &'a crate::hide::Consts,
    goal: &'a mut Option<([f32; 3], f32)>,
    unit: Option<crate::hide::UnitLook>,
    look: &'a mut Option<u32>,
    team: u32,
    alert_level: u8,
    /// lane aigoto2: None the player's follow; Some(the AI master's top a HOLD) else
    master_hold: Option<Option<bool>>,
    /// lane aigoto2: the follower a Navy SEAL (GetDefaultRouteType: PATH_DEFAULT; an enemy's the basic planner,
    /// m_restrained the constructor's false)
    navy: bool,
    /// lane aibody18: the controller's carried look words and the look's constants (`None`: not carried -- the look
    /// mode taken as the creation's 0 and nothing written, as before), and the game's stream for their draws
    ctl_look: Option<(&'a mut crate::goal::Look, &'a crate::goal::LookConsts)>,
    rand: &'a mut dyn FnMut() -> i32,
    /// (lane n50) the controller's ONE goal (`m_goal`, carried: `None` not), which the hide point is: SetGoalPos(3) and
    /// ClearGoal(3) write it (`goal` above is the follow's own copy of that point, kept while the goal holds it)
    ctl_goal: Option<&'a mut crate::goal::Goal>,
}

impl followtick::PathOps for Ops<'_, '_> {
    fn set_template(&mut self, snake: bool) -> Result<(), &'static str> {
        self.path.set_template(snake.then(|| aipath::Template::from_snake(self.snake)));
        Ok(())
    }
    fn flags1c(&mut self, set: u32, clear: u32) {
        self.path.set_flags1c(set, clear);
    }
    fn flags20(&mut self, set: u32, clear: u32) {
        self.path.set_flags20(set, clear);
    }
    fn abort_plan(&mut self) -> Result<(), &'static str> {
        self.path.abort_plan(self.w)
    }
    /// CSealCtrlAi::SetRoute(loc) (OVL2 0x5623B0) for a Navy SEAL in the follow: DropRoute, RegisterPathPlan from
    /// m_mapLocValid; the path type PATH_DEFAULT (GetDefaultRouteType: a Navy SEAL not in GOTO), bias 1, the search
    /// limit and m_pathTolerance 0. SetAiMode(3) inside a follow: refused below (the controller's mode words are
    /// not carried here -- every record's g line after the step keeps mode 6).
    fn set_route(&mut self, goal: Loc) -> Result<bool, &'static str> {
        let drop = |p: &mut Path, w: &aipath::World| -> Result<(), &'static str> {
            p.abort_plan(w)?;
            if p.clear(w)? {
                if p.set_path_type(0) {
                    p.type_bias = 1.0;
                }
                p.search_limit = 0;
            }
            Ok(())
        };
        let start = self.here;
        let ok = if start == goal {
            drop(self.path, self.w)?;
            true
        } else {
            let trav = self.w.maps.map(goal.map).and_then(|m| m.cell(goal)).is_some_and(crate::aimap::Map::traversable);
            if trav {
                drop(self.path, self.w)?;
                aipath::register(self.c, self.w, start, &[goal], self.path)?
            } else {
                false
            }
        };
        if ok {
            let kind = if self.navy { aipath::PATH_DEFAULT } else { crate::gotoai::enemy_route_type(false) };
            if self.path.set_path_type(kind) {
                self.path.type_bias = 1.0;
            }
            self.path.search_limit = 0;
            // (lane n48) SetRoute's last call, func_0056C080(this, &m_path, &start): the plan just registered is still
            // planning (or the route was dropped), so its first arm -- m_60c 0, the leg's cell (neither read here) and
            // ClearLook(AIL_DEPLOY), which drops a look of mode 9 (the glance's) with SetDefaultLookParams' draws on the
            // game's stream. cb-shoot-3's SEAL 5 at 1132: the follow back after its avoidance (step 0 -> 2), the
            // glance's look of 1127 cleared there with two draws (the record's `l O 0 1` inside `l X 9`, before `F`).
            // A look not carried is the creation's mode 0: nothing to drop, as before
            if let Some((l, k)) = self.ctl_look.as_mut()
                && l.mode == 9
            {
                let mut d = crate::goal::LiveDraws { rand: &mut *self.rand, used: 0 };
                crate::goal::look_call(l, k, 9, &crate::goal::LookOp::Clear, &mut d).map_err(|_| "SetRoute's func_0056C080: ClearLook(AIL_DEPLOY) refused")?;
            }
        }
        Ok(ok)
    }
    fn is_idle(&self) -> bool {
        self.path.is_idle()
    }
    fn first(&self) -> Option<Loc> {
        self.path.points.first().map(|p| p.loc)
    }
    fn rebuild_legs(&mut self) -> Result<(), &'static str> {
        if self.path.template.is_some() {
            self.path.set_template(Some(aipath::Template::from_snake(self.snake)));
        }
        self.path.rebuild_legs(self.w, true)
    }
    fn length(&mut self) -> f32 {
        self.path.get_length(true)
    }
    fn can_travel_line(&self, from: Loc, to: Loc) -> Result<bool, &'static str> {
        let m = self.w.maps.map(from.map).ok_or("CanTravelLine on no map")?;
        Ok(m.can_travel_line(from, to, self.w.maps.action_offset))
    }
    /// SetHideLook for a Navy SEAL following the player: LookAllowed(AIL_NORMAL) with the look mode 0 (the
    /// creation's, nothing here sets another), so the squad's look (GetMyLookDir of m_b0) through
    /// func_00559580(m_mapLocValid, it, 0x40000, 0, 10, 0) -- SetLookDirW(AIL_NORMAL, dir) answers true for a map
    /// direction; ModifyLookFlags(5, 0) not carried (the look not driven). An escortee's (m_e8) refused.
    fn set_hide_look(&mut self, m6c: u32, fdir: [f32; 3]) -> Result<bool, &'static str> {
        if m6c & 2 != 0 {
            return Ok(true);
        }
        if self.team & 0x20000 != 0 {
            return Err("SetHideLook: an escortee's look (m_e8) not carried");
        }
        // lane aigoto2: DrivenByAi(m_master): SetLookPosW(AIL_CORPSE, the hold's point) when the master's top is a
        // HOLD with its flags' bit 5 and active; else nothing set (false: flag 2 stays clear)
        if let Some(hold) = self.master_hold {
            return match hold {
                Some(false) => Ok(false),
                Some(true) => Err("SetHideLook: an AI master's HOLD (its flags' bit 5, m_active and point) not carried"),
                None => Err("SetHideLook: the AI master's top state not known"),
            };
        }
        // (lane aibody18) LookAllowed(AIL_NORMAL) on the carried look mode: a look of a higher mode holds -- nothing set
        if let Some((l, _)) = self.ctl_look.as_ref()
            && !(crate::follow::AIL_NORMAL >= l.mode as i32)
        {
            return Ok(false);
        }
        let unit = self.unit.ok_or("SetHideLook: the follower's squad (GetMyLookDir) not given")?;
        let d = crate::hide::my_look_dir(&unit, fdir);
        match crate::hide::best_dir(self.w.maps, self.here, Some(d), 0x40000, 10, self.hide.order, self.hide.slack)? {
            Some((dir, _, _)) => {
                *self.look = Some(dir);
                // (lane aibody18) SetLookDirW(AIL_NORMAL, dir) and ModifyLookFlags(5, 0) on the carried words, the
                // SetDefaultLookParams draws on the game's stream (`follow::hide_look_set`, tests/follow_look_record.rs)
                if let Some((l, k)) = self.ctl_look.as_mut() {
                    let mut ld = crate::goal::LiveDraws { rand: &mut *self.rand, used: 0 };
                    return crate::follow::hide_look_set(l, k, dir, &mut ld);
                }
                Ok(true)
            }
            None => Err("SetHideLook: func_00559580 on no map (the direction 0 answered)"),
        }
    }
    /// m_aware_counter taken 0 (CEntity::CountAwareness: no live enemy holds it aware -- every step-4 frame of
    /// the eight meets is that answer's, tests/follow_hide.rs; lane sense3's sightings will move it)
    fn hide_cell(&mut self, at: Loc, mloc: Loc, fdir: [f32; 3]) -> Result<Loc, &'static str> {
        let mut to = at;
        if at.map == mloc.map {
            let back = [-fdir[0], -fdir[1], -fdir[2]];
            if let Some((_, out, found)) = crate::hide::best_dir(self.w.maps, at, Some(back), 0xd0003, self.hide.search, self.hide.order, self.hide.slack)? {
                to = out;
                let kind = self.w.maps.map(to.map).and_then(|m| m.cell(to)).is_some_and(followtick::kind_ok);
                if !kind && (!(found < self.hide.few as i32) || cell_dist(at, mloc) > cell_dist(to, mloc)) {
                    to = at;
                }
            }
        }
        Ok(to)
    }
    /// SetGoalPos(GOAL 3, cell, 5.0): the cell's centre (none: nothing set). (lane n50) On the controller's goal when
    /// carried: the point a goal of a higher kind refuses, and it drops the scan's direction (kind 1: the record's `G`
    /// inside the `H`) -- the scan's SetGoalDir(1) then refused while it holds (cb-shoot-5's bravo1 at 1826).
    fn set_hide_goal(&mut self, to: Loc) -> Result<(), &'static str> {
        if let Some(p) = self.w.maps.cell_center(to) {
            let set = match self.ctl_goal.as_deref_mut() {
                Some(g) if std::env::var_os("N50_NO_GOAL3").is_none() => crate::goal::set_goal_pos(g, 3, Some(p), 5.0),
                _ => true,
            };
            if set {
                *self.goal = Some((p, 5.0));
            }
        }
        Ok(())
    }
    fn moving(&self) -> bool {
        self.goal.is_some()
    }
    /// StampHas(m_stamp, ~0): CAiStamp's m_8, a byte -- the alert record's level (lane ai11: carried)
    fn stamped(&self) -> Result<bool, &'static str> {
        Ok(self.alert_level != 0)
    }
    fn clear_goal3(&mut self) {
        *self.goal = None;
        if let Some(g) = self.ctl_goal.as_deref_mut() {
            crate::goal::clear_goal(g, 3);
        }
    }
    fn extend(&mut self, from: Loc, to: Loc) -> Result<bool, &'static str> {
        if self.path.template.is_some() {
            self.path.set_template(Some(aipath::Template::from_snake(self.snake)));
        }
        aipath::extend_path(self.c, self.w, self.path, from, to)
    }
}

/// SetHideLook as func_005FAE70 and HideCheck call it (see `Ops::set_hide_look`): the look set, true; m_6c's bit
/// the caller's.
fn hide_look(c: &Consts, maps: &AiMaps, f: &mut Follower, here: Loc, team: u32, fdir: [f32; 3], look_mode: Option<i8>) -> Result<bool, String> {
    if f.st.m6c & 2 != 0 {
        return Ok(true);
    }
    // (lane n50) LookAllowed(AIL_NORMAL): a look of a higher mode holds (sn5-meet6B SEAL 4 at 2111: its attack look,
    // mode 7) -- false, and func_005FAE70 stops the throttles. The controller's look as StateTick left it (None: not
    // carried, the test not made). Control N73_HIDE_ANY_LOOK=1
    if let Some(mode) = look_mode
        && !(crate::follow::AIL_NORMAL as i8 >= mode)
        && std::env::var_os("N73_HIDE_ANY_LOOK").is_none()
    {
        return Ok(false);
    }
    if team & 0x20000 != 0 {
        return Err("SetHideLook: an escortee's look (m_e8) not carried".into());
    }
    let unit = f.unit.ok_or("SetHideLook: the follower's squad (GetMyLookDir) not given")?;
    let d = crate::hide::my_look_dir(&unit, fdir);
    match crate::hide::best_dir(maps, here, Some(d), 0x40000, 10, c.hide.order, c.hide.slack)? {
        Some((dir, _, _)) => {
            f.look = Some(dir);
            Ok(true)
        }
        None => Err("SetHideLook: func_00559580 on no map (the direction 0 answered)".into()),
    }
}

/// func_0056A130(ai, to, &w, 7.5) as CSealCtrlAi::CreepTick walks it toward the hide cell: clear (true) or blocked
/// / an entity met (false). `crate::ai::seal_line_walk` over the follower's place and cell.
#[allow(clippy::too_many_arguments)]
fn hide_walk(c: &Consts, maps: &AiMaps, f: &Follower, body: &Body, face: [f32; 2], here: Loc, occupied: &dyn Fn(Loc) -> bool, to: Loc, dt: f32) -> Result<bool, String> {
    line_walk(c, maps, f, body, face, here, occupied, to, 9, None, dt)
}

/// (lane aibody15) func_0056A130(ai, to, &w, 7.5) for any state (`ai_state`: the follow's carries the restraint) and the
/// world's vehicles (`None`: not known) -- `crate::ai::seal_line_walk` over the SEAL's place and cell.
#[allow(clippy::too_many_arguments)]
pub fn line_walk(c: &Consts, maps: &AiMaps, f: &Follower, body: &Body, face: [f32; 2], here: Loc, occupied: &dyn Fn(Loc) -> bool, to: Loc, ai_state: i32, vehicles: Option<usize>, dt: f32) -> Result<bool, String> {
    // func_0056A760 with no vehicle in the world: CEntity::invalidId for every cell asked (as mode 3's walk)
    let noveh = std::cell::RefCell::new(std::collections::VecDeque::from(vec![u32::MAX; if vehicles == Some(0) { 256 } else { 0 }]));
    let mut leg = f.leg.clone();
    leg.pos = body.pos;
    leg.face = face;
    leg.speed = f.speed;
    leg.thr = [f.thr[0], f.thr[1]];
    leg.stance = f.stance;
    leg.body_state = body.state;
    let map0 = maps.map(here.map).ok_or("the follower's map")?;
    // (lane ai8) the walk's cell index is the layer's (the runs'), not y * nx + x
    let occ = |i: usize| -> bool { map0.loc_of_index(i).is_some_and(occupied) };
    let t = crate::ai::TickIn {
        leg,
        path_len: 0,
        tail: vec![],
        here,
        map_loc: Some(here),
        restrained: Some(false),
        alert_rec: None,
        ai_state,
        body_state: body.state,
        top_state: body.top_state,
        top_anim: body.top_anim,
        ladder_anims: c.ladder_anims,
        maps,
        occupied: &occ,
        vehicles: (vehicles == Some(0)).then_some(&noveh),
        ai_present: true,
        alert: None,
        dt,
        neg_last_refused: false,
        live: None,
    };
    let r = crate::ai::seal_line_walk(&t, to, 7.5).map_err(|e| format!("the hide creep's line walk: {e}"));
    Ok(r?.is_none())
}

/// Lane ai11: ShouldAvoid(a, b, data_00651028) (ai/seal_airesponse.cpp) for a follower `a` meeting `b`: the
/// distance argument is the constant under its static `range` (225), so the test runs; `b` the player (not AI
/// driven): either moving (is_moving over s_avoidSpeed 50) and `a` upright; `b` a follower: false prone, true
/// otherwise (no follower is in AI_STATE_AVOID here: its push is refused); then `a` restrainable and not restrained
/// answers false -- m_restrainable from the team (CSealCtrlAi's set-up: bit 0x10000000; 0x20000 with 0x80000000
/// under data_0045A0C1 clear, refused: that flag is not read here); a follower's m_restrained is false.
pub fn should_avoid(a_vel: [f32; 3], a_stance: i32, a_team: u32, b_vel: [f32; 3], b_stance: Option<i32>) -> Result<bool, &'static str> {
    const AVOID_SPEED: f32 = 50.0;
    let r = match b_stance {
        None => {
            let moving = crate::tick::is_moving(b_vel, AVOID_SPEED) || crate::tick::is_moving(a_vel, AVOID_SPEED);
            moving && (a_stance == 0 || a_stance == 1)
        }
        Some(s) => s != 2,
    };
    if a_team & 0x2_0000 != 0 && a_team & 0x8000_0000 != 0 {
        return Err("ShouldAvoid: m_restrainable under data_0045A0C1 (not read)");
    }
    let restrainable = a_team & 0x1000_0000 != 0;
    Ok(r && !restrainable)
}

/// Lane ai11: `func_00556370` (seal_ai.cpp, OVL2 0x556370: the alert record's tick) for the follower with no
/// record -- [`crate::tick::alert_tick_with`] on inputs of ours: the follow state's Virtual38 (CAiState's, true),
/// mode 6 (no ladder test), InGroup (the caller's), the clock, the throttles as the frame found them, m_mapLoc (the
/// cell under the SEAL now), the cause's fields by its id, func_005FD620's point in FollowMode (2 none; 3 the
/// planned path's last point; 4 the goal's cell). Its writes made here: the record, level 1's follow step (3:
/// FollowRouteBack -- the path's back popped and the leg set from its centre to the next, func_0056C080's; 4/5:
/// ClearGoal). Refused, by name: a push (AI_STATE_AVOID's CAiSAvoid, AI_STATE_PATHRECOVER's CAiSPathRecover --
/// neither state is written record-free), the way past another (func_00557190: no `Y` line here). Answers
/// (true: mode 4 in place of the dispatch, SetDoAiMapCollide(true) asked).
/// Lane aigoto: `state` the stack's top and kinds when the follow is not on top (an enemy's script under ai::GOTO:
/// no follow point, FollowMode 2); `None` the follow's.
pub(crate) fn alert_tick(
    c: &Consts,
    maps: &AiMaps,
    f: &mut Follower,
    body: &Body,
    al: &AlertIn,
    state: Option<(i32, &[i32])>,
    dt: f32,
) -> Result<(bool, bool, Option<[f32; 3]>, bool), String> {
    let group = al.group.ok_or("func_00556370: InGroup (the controller's group) not computed")?;
    let map_loc = maps.location(body.pos);
    if f.alert.level == 2 && map_loc.is_none() {
        return Err("func_00556370: m_mapLoc off the AI maps at a level-2 record (CellSteps of the invalid cell)".into());
    }
    let who = if f.alert.who != 0 {
        let w = (al.who)(f.alert.who).ok_or("func_00556370: the cause's SEAL not known")?;
        Some((w, crate::tick::Who { id: f.alert.who, kind: 2, alive: true, player: w.player, ai: w.ai, pos: w.pos, vel: w.vel, loc: w.loc }))
    } else {
        None
    };
    // lane ai12: func_00557190, the way past the cause (asked by level 1 with no avoid flag): computed from the
    // follower's own m_velW, m_posW and m_throttle[0] and the cause's, its effects kept for when the tick asks it
    let way = who.map(|(w, _)| {
        crate::tick::way_past(&crate::tick::WayLine {
            other: f.alert.who,
            mv: body.vel,
            ov: w.vel,
            mp: body.pos,
            op: w.pos,
            player: w.player,
            ai: w.ai,
            t0: f.thr[0],
            o0: w.thr0,
            ..Default::default()
        })
    });
    let who = who.map(|(_, w)| w);
    // FollowMode and func_005FD460's point (the follow state on top: m_7c 4, m_7d 3, else 2 -- no point)
    let fm = if state.is_some() {
        2
    } else if f.st.m7c {
        4
    } else if f.st.m7d {
        3
    } else {
        2
    };
    let fp = match fm {
        3 if !f.path.points.is_empty() && f.path.state == aipath::COMPLETE => {
            let l = f.path.points[f.path.points.len() - 1].loc;
            maps.cell_center(l).map(|p| (true, l.word(), p))
        }
        4 => f.goal.and_then(|(gp, _)| maps.location(gp).map(|l| (true, l.word(), gp))),
        _ => None,
    }
    .unwrap_or((false, u32::MAX, [0.0; 3]));
    let l = crate::tick::TickLine {
        before: f.alert,
        v38: true,
        ladder: false,
        group,
        clock: al.clock,
        thr: [f.thr[0], f.thr[1]],
        top: state.map_or(crate::stack::FOLLOW, |s| s.0),
        stack: state.map_or(vec![crate::stack::FOLLOW], |s| s.1.to_vec()),
        map_loc: map_loc.map_or(u32::MAX, |l| l.word()),
        who,
        follow_point: fp,
        follow_mode: fm,
        ..Default::default()
    };
    // (lane n47) the avoid's push answered by the caller's stack (CanPushAiState); the stack's push itself, the follow's
    // SIGNAL_2 and CAiSAvoid::Begin are the caller's once it took (`Follower::avoid_pushed`)
    let refuse_push = |kind: i32| -> Result<bool, &'static str> {
        if kind == crate::tick::AVOID {
            match al.can_push_avoid {
                Some(f) => f(),
                None => Err("func_00556370's push of AI_STATE_AVOID: the controller's state stack not carried (CanPushAiState)"),
            }
        } else {
            Err("func_00556370's push of AI_STATE_PATHRECOVER (CAiSPathRecover: not written record-free)")
        }
    };
    let o = crate::tick::alert_tick_with(al.tick, &l, dt, way.map(|w| w.r), al.k, Some(&refuse_push)).map_err(|e| e.to_string())?;
    let fudge_w: Option<[f32; 3]> = None;
    if o.way {
        let w = way.ok_or("func_00557190 with no cause")?;
        // SetThrottle(0, t * 0.95) and SetFudgeVelW (m_fudge_velW: ComputeNextPosition adds it to m_next_velw).
        // (lane n46) SetThrottle writes the GOAL (`thg`), not the throttle the pulls read: cb-shoot-3's SEAL 4 at 1020,
        // the record's `t` line after this tick thr 0.99988 / thg 0.94989, then PathFollowTick's PullAlong from
        // m_throttle[0] 0.99988 (the `g` line 0.99991) and its own SetThrottle over the goal. Written into the throttle,
        // the leg pulled from 0.94989 (0.96331) and the SEAL ran 3.6% slow.
        if let Some(t) = w.thg0 {
            f.thg[0] = t;
        }
        // (lane ai8) but CSealCtrlAi::Tick, at the head of the body's Tick (before ComputeNextPosition), sets m_fudge_velW
        // = m_780 (FudgeDecay's; no writer of m_780 on these paths: zero) unless m_3f4 is 5 -- the follow's mode is 6, a
        // mover's 1, 3 or 4: the SEAL does not move by it (corpseC SEAL 3 at 1041: the record's Y line fv (-17.4, 0,
        // -13.4), its N line f44 0). Only a mode-5 frame would keep it
        let _ = w.fudge;
        if trace() {
            eprintln!("[ai12] {} way past {}: {:?}", al.me, f.alert.who, w);
        }
    }
    if trace() && (o.after.level != f.alert.level || o.r || o.follow_step.is_some()) {
        eprintln!("[ai11] {} tick: level {} -> {}, r {}, step {:?}, clock {}", al.me, f.alert.level, o.after.level, o.r, o.follow_step, al.clock);
    }
    if o.push == Some((crate::tick::AVOID, true)) {
        // CAiSAvoid::Begin(seal, AlertOf(ai)->m_who, 20): the cause as the tick found it
        f.avoid_pushed = Some(f.alert.who);
    }
    f.alert = o.after;
    let mut deploy_cleared = false;
    match o.follow_step {
        Some(3) => {
            // FollowRouteBack (seal_ai.cpp's inline): PopPoint, or m_mapLocValid when the path has none; then
            // func_0056C080 from it -- [`crate::gotoai::deploy`]: with points left the leg from its centre to the new
            // back, with none left (lane aibody26: the path's last point popped) m_60c 0, m_leg_cell the cell (not carried: unread here) and
            // ClearLook(AIL_DEPLOY) -- the leg's words as they were
            let to = match f.path.pop_point() {
                Some(l) => l,
                None => f.here.ok_or("FollowRouteBack on an empty path: m_mapLocValid never found")?,
            };
            deploy_cleared = crate::gotoai::deploy(maps, f, Some(to))?;
            if trace() && f.path.points.is_empty() {
                eprintln!("[ai11] {} FollowRouteBack: the path's last point popped ({:?}): func_0056C080's first arm, clock {}", al.me, to, al.clock);
            }
        }
        Some(_) => f.goal = None,
        None => {}
    }
    let _ = c;
    Ok((o.r, o.collide, fudge_w, deploy_cleared))
}

/// Lane ai11: func_00562C80(ai, STANCE_PRONE) for a follower (seal_ai.cpp, OVL2 0x562C80): lying down is allowed
/// unless the target is held and seen (and not under bit 16 without 17) and stands steeply above or below or within
/// 250 (`exposed`), the cell at m_mapLocValid bars it (CellBarsProne: an action, or inside for a Navy SEAL, or soil
/// 7, 6, 11 or 2), or the SEAL is hurt (only a non-Navy SEAL: never a follower) -- all overruled by a kind-27 state on
/// the stack (m_10 bit 27) or a restrained SEAL outside the follow (a follower is in it). The target's test is read
/// only when the target is seen: refused then (its vector and the AI bits 16/17 are the perception's).
pub fn prone_room(maps: &AiMaps, here: Loc, al: &AlertIn) -> Result<bool, String> {
    prone_room_at(maps, here, al.stack_m10, al.target_seen)
}

/// `prone_room` on the words it reads (the stack's m_10, the target seen), kept for a PostTick run after the frame.
pub fn prone_room_at(maps: &AiMaps, here: Loc, stack_m10: Option<u32>, target_seen: Option<bool>) -> Result<bool, String> {
    let m10 = stack_m10.ok_or("func_00562C80: the state stack's m_10 not computed")?;
    if m10 & (1 << 27) != 0 {
        return Ok(true);
    }
    if target_seen.ok_or("func_00562C80: the AI's target (func_0060A850) not computed")? {
        return Err("func_00562C80: a seen target's exposure test (its m_vec, m_distSq and AI bits 16/17) not written".into());
    }
    let barred = match maps.map(here.map).and_then(|m| m.cell(here)) {
        None => false,
        Some(c) => c & 0x80 != 0 || c & 0x0100_0000 != 0 || matches!(c & 0x1f, 7 | 6 | 11 | 2),
    };
    Ok(!barred)
}

/// `AI11_ALERT=1`: the alert's raises and tick changes printed.
fn trace() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("AI11_ALERT").is_some())
}

fn cell_dist(a: Loc, b: Loc) -> i32 {
    (a.x as i32 - b.x as i32).abs() + (a.y as i32 - b.y as i32).abs()
}

/// (lane ai1) The controller's own goal (`m_goal`: ScanTick's SetGoalDir(1) the writer live) as the follow's
/// CreepTick reads it, with what CSealCtrlAi::ComputeTurnThrottle reads (m_aware's value, the look mode AIL_DEPLOY).
pub struct CtlGoal<'a> {
    pub goal: &'a mut crate::goal::Goal,
    pub aware: f32,
    pub look9: bool,
}

/// `func_005FD460(ai, .., FollowMode = 6)` (seal_aifollow.cpp, OVL2 0x5FD460): the point MasterSees tests the master's
/// wedge against -- the follow's m_7c: mode 4, the controller's goal point (m_goal_pos_valid; its cell found); else m_7d:
/// mode 3, the planned path's last cell (COMPLETE); else none. (lane n50) Ours took mode 3 always: in the hide creep (m_7c)
/// the point was none and MasterSees false, so CreepTick ran without the walk (p11-dive-hf 1690: able2's creep to its
/// hide cell, the record's `K 1 1 0` and thg (-1, 1, 0); ours stopped). The controller's goal not carried: the follow's
/// hide point (the kind-3 goal it mirrors). Control N50_NO_MODE4_POINT=1: mode 3 always, as before.
fn follow_point(f: &Follower, maps: &AiMaps, g: Option<&CtlGoal<'_>>) -> Option<[f32; 3]> {
    let mode3 = || {
        if !f.path.points.is_empty() && f.path.state == aipath::COMPLETE {
            maps.cell_center(f.path.points[f.path.points.len() - 1].loc)
        } else {
            None
        }
    };
    if std::env::var_os("N50_NO_MODE4_POINT").is_some() {
        return mode3();
    }
    if f.st.m7c {
        let p = match g {
            Some(g) => g.goal.pos_valid.then_some(g.goal.pos),
            None => f.goal.map(|g| g.0),
        };
        p.filter(|&p| maps.location(p).is_some())
    } else if f.st.m7d {
        mode3()
    } else {
        None
    }
}

/// (lane ai1) CSealCtrlAi::CreepTick(dT, false) (seal_ai.cpp 0x566F50's body) on the controller's goal where the follow
/// holds no hide point of its own: no valid part, StopThrottles(false); else CSealCtrl::CreepTick (`crate::ai::creep`,
/// no walk) and the goal's valid bits as it leaves them -- none left, ClearGoal(kind) (SetAiMode(1) only from mode 4:
/// the follow's is 6). Answers the throttle goals the creep set (none: stopped). A goal not carried (`None`): the stop,
/// as before (no writer of the goal known for that follower).
fn creep_ctl(c: &Consts, f: &mut Follower, g: Option<&mut CtlGoal<'_>>, body: &Body, dt: f32) -> Option<[f32; 3]> {
    let Some(g) = g.filter(|g| g.goal.pos_valid || g.goal.dir_valid) else {
        f.thr = [0.0; 4];
        return None;
    };
    let ci = crate::ai::CreepIn {
        pos_valid: g.goal.pos_valid,
        dir_valid: g.goal.dir_valid,
        goal_pos: g.goal.pos,
        goal_dir: g.goal.dir,
        tolerance: g.goal.tolerance,
        speed: f.speed,
        pos: body.pos,
        face: [-body.row2[0], -body.row2[2]],
        thr: [f.thr[0], f.thr[1]],
        walk: false,
        mode: 6,
        alert: g.aware,
        look_mode: if g.look9 { 9 } else { 0 },
        navy_seal: f.navy,
    };
    let o = crate::ai::creep(c.ai, &ci, dt);
    g.goal.pos_valid = o.pos_valid;
    g.goal.dir_valid = o.dir_valid;
    if !g.goal.pos_valid && !g.goal.dir_valid {
        let k = g.goal.kind;
        crate::goal::clear_goal(g.goal, k);
    }
    Some(o.goal.unwrap_or(f.thg))
}

/// One frame of the follower `f` after its master (the player). `occupied`: the map's occupied cells (each
/// SEAL's cell); `rand`: the game's one stream.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    c: &Consts,
    maps: &AiMaps,
    f: &mut Follower,
    snake: &mut crate::snake::Snake,
    body: &Body,
    m: &Master,
    team: u32,
    occupied: &dyn Fn(Loc) -> bool,
    plan_occupied: &dyn Fn(Loc) -> bool,
    al: &AlertIn,
    rand: &mut dyn FnMut() -> i32,
    dt: f32,
    ctl_look: Option<(&mut crate::goal::Look, &crate::goal::LookConsts)>,
    mut ctl_goal: Option<CtlGoal<'_>>,
    covered: Option<(i32, &[i32])>,
) -> Result<Out, String> {
    // lane aigoto2: CheckMaster's flag 8 -- a Navy SEAL behind an AI master asks ClosingIn(m_master) (not written);
    // anyone else clears it (SetFlag(8, false)), as behind the player
    if f.navy && !m.player {
        return Err("CAiSFollow::CheckMaster: a Navy SEAL behind an AI master (ClosingIn) not written".into());
    }
    let w = aipath::World { maps, occupied };
    // m_mapLocValid: the cell under the SEAL, the last found kept
    if let Some(l) = maps.location(body.pos) {
        f.here = Some(l);
    }
    let here = f.here.ok_or("the follower's cell (m_mapLocValid) never found")?;
    // (lane n50) the last frame's PostTick stance step if no pass after the body's frame ran it: the body as handed in
    // is the one that frame's Tick left
    post_tick_stance(f, maps, body.state)?;
    // the planner's task: the queued route planned (the records' answer the next frame); the template is the
    // master's snake by pointer in the game: its state now
    if f.path.template.is_some() {
        f.path.set_template(Some(aipath::Template::from_snake(snake)));
    }
    // (lane n50) the planner's task ran at the last frame's end, before this frame's UpdateAiMapLoc: the occupied cells
    // as they stood then (sn5-meet6B 2166: SEAL 3's own cell (78,155) blocks its smoothing's first line -- the record's
    // (79,154) kept; with this frame's cells it was free and the path took (80,153))
    aipath::tick_planner(c.plan, &aipath::World { maps, occupied: plan_occupied }, &mut f.path).map_err(|e| format!("the planner: {e}"))?;
    // CSealCtrlAi::PreTick's follow dispatch (func_005FAE70), after the Tick below
    let face = [-body.row2[0], -body.row2[2]];
    let mut goal = [0.0f32; 3];
    let point = follow_point(f, maps, ctl_goal.as_ref());
    let mut see = followtick::SeeIn {
        team,
        master_weapon_state: m.weapon_state,
        master_pos: m.pos,
        master_row2: m.row2,
        // func_005561C0 (OVL2 0x5561C0, disassembled: the map's layer-0 cell by its rows' runs, byte 3 bit 0 --
        // the cell word's bit 24); a cell off the runs reads the word before the layer (refused)
        master_inside: match maps.map(m.loc.map) {
            None => Some(false),
            Some(mp) => Some(mp.cell(m.loc).ok_or("MasterSees: the master's cell off its map's runs (func_005561C0 reads past them)")? & 0x0100_0000 != 0),
        },
        pos: body.pos,
        body_state: body.state,
        point,
    };
    let mut hide = false;
    // m_fudge_velM on PreTick's entry: CSealCtrlAi::Tick's m_fudge_velM = m_78c (FudgeDecay of zero: nothing on
    // the follow's path calls SetFudgeVelW)
    let mut fudge = [0.0f32; 3];
    // the creep's frame (CSealCtrlAi::CreepTick(dT, walk), lane ai10): the goal the hide cell's
    let creep_in = |f: &Follower, gp: [f32; 3], tol: f32, walk: bool| crate::ai::CreepIn {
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
        mode: 6,
        // read only by the direction's turn (no goal direction here)
        alert: 0.0,
        look_mode: 0,
        navy_seal: f.navy,
    };
    // lane ai11: func_00556370, PreTick's alert tick (before StateTick and the dispatch) on the throttles as the
    // frame found them; its true answer runs mode 4 -- CreepTick(dT, false) -- in place of func_005FAE70
    // (lane n47) `covered`: the stack as the alert tick found it when another state was on top -- the frame the avoidance
    // popped in StateTick (the caller's, before this): the follow's Tick did not run, only its dispatch (mode 6 again)
    f.avoid_pushed = None;
    let (alert_r, alert_collide, fudge_w, deploy_cleared) = alert_tick(c, maps, f, body, al, covered, dt)?;
    // (lane n47) the avoid pushed (PushAiState's SIGNAL_0 own part: ClearGoal(GOAL_NONE) -- the game's one m_goal, the
    // follow's hide point with it): StateTick ticks the avoidance, not the follow, and the dispatch is mode 4's
    let pushed = f.avoid_pushed.is_some();
    if pushed {
        f.goal = None;
        if let Some(g) = ctl_goal.as_mut() {
            crate::goal::clear_goal(g.goal, 0);
        }
    }
    let state_tick = covered.is_none() && !pushed;
    let mut ctl_look = ctl_look;
    if deploy_cleared {
        // (lane aibody26) func_0056C080's ClearLook(AIL_DEPLOY) on the controller's carried look: only a look of
        // mode 9 is dropped (the defaults back, SetDefaultLookParams(AIL_NORMAL, changed)'s draws on the game's stream)
        match ctl_look.as_mut() {
            None => return Err("FollowRouteBack's ClearLook(AIL_DEPLOY): the controller's look not carried".into()),
            Some((l, k)) if l.mode == 9 => {
                let mut d = crate::goal::LiveDraws { rand: &mut *rand, used: 0 };
                crate::goal::look_call(l, k, 9, &crate::goal::LookOp::Clear, &mut d).map_err(|e| format!("FollowRouteBack's ClearLook(9): {e}"))?;
            }
            Some(_) => {}
        }
    }
    // (lane ai6) CSealCtrlAi::PreTick's StateTick: the follow's Tick (CAiSFollow::Tick) after the alert tick and BEFORE the
    // mode's dispatch -- the record's order each frame is F (the Tick), t (after StateTick), f (func_005FAE70's entry):
    // the dispatch reads the flags this frame's Tick left (corpseC SEAL 7's path follow at 447, a frame late before)
    if state_tick {
        let sloc = here;
        let inp = followtick::In {
            mpos: m.pos,
            mvel: m.vel,
            fdir: m.fdir,
            mloc: m.loc.word(),
            spos: body.pos,
            sloc: sloc.word(),
            free_navy_seal: f.navy,
            team,
            point_mode: false,
        };
        let st_in = followtick::StanceIn {
            stance: f.stance,
            asked: f.asked,
            pos: body.pos,
            master_stance: m.state,
            master_pos: m.pos,
            master_row2: m.row2,
            master_is_player: m.player,
            navy: f.navy,
            team,
        };
        let fr = followtick::front(c.front, maps, &mut f.st, snake, &inp).map_err(|e| format!("CAiSFollow::Tick: {e}"))?;
        match fr {
            followtick::Front::Start => {
                // GetDuckStance(master, StanceOf(master)), SetStanceDelayed(stance, -1), CreepTick(dT, false)
                let mut s = if (0..=2).contains(&m.state) { m.state } else { return Err("the start's StanceOf(the master's state)".into()) };
                if let Some(d) = followtick::duck_stance(&st_in) {
                    s = d;
                }
                if s != f.asked {
                    let r = 4.656_613e-10f32 * rand() as f32;
                    f.m280 = 0.25 + (1.2 - 0.25) * r;
                    f.asked = s;
                }
                // (lane ai1) CreepTick(dT, false) on the controller's goal: none valid, StopThrottles(false); else the
                // throttle goals set (the throttles kept: the body ticks on them -- Road2's turn at its follow's start)
                if let Some(g) = creep_ctl(c, f, ctl_goal.as_mut(), body, dt) {
                    f.thg = g;
                }
            }
            followtick::Front::PointMode => return Err("the point-out's look not written".into()),
            followtick::Front::Goal { close, near, in_path } => {
                if f.st.path_flag8 {
                    f.path.set_flags1c(8, 0);
                } else {
                    f.path.flags &= !8;
                }
                let si = followtick::StepIn {
                    close,
                    near,
                    in_path,
                    at: here,
                    mloc: m.loc,
                    master_speed: crate::follow::length(m.vel),
                    m64: ((f.st.off[1] as f32 * c.front.cell).powi(2) + 0.0 + (-(f.st.off[0] as f32) * c.front.cell).powi(2)).sqrt(),
                    master_max_fwd: m.max_fwd,
                    // the player's CSealCtrl::m_speed: the constructor's 1.0 (seal_control.cpp; only func_00570F90, an
                    // AI's, writes it)
                    master_ctl_speed: m.ctl_speed,
                    master_is_player: m.player,
                    dt,
                    fdir: m.fdir,
                    timer: f.timer,
                };
                let mut ops = Ops {
                    path: &mut f.path,
                    w: &w,
                    c: c.plan,
                    snake,
                    here,
                    hide: c.hide,
                    goal: &mut f.goal,
                    unit: f.unit,
                    look: &mut f.look,
                    team,
                    alert_level: f.alert.level,
                    master_hold: (!m.player).then_some(m.hold),
                    navy: f.navy,
                    ctl_look: ctl_look.as_mut().map(|(l, k)| (&mut **l, *k)),
                    rand: &mut *rand,
                    ctl_goal: ctl_goal.as_mut().map(|g| &mut *g.goal),
                };
                // HideCheck, then StanceCheck(ai, close || near, hide), then the steps
                let hide = followtick::hide_check(&mut f.st, &si, &mut ops).map_err(|e| format!("CAiSFollow::Tick: {e}"))?;
                if let Some((s, d)) = followtick::stance_check(&st_in, close || near, hide, &mut *ops.rand) {
                    f.asked = s;
                    f.m280 = d;
                }
                let o = followtick::steps_after(c.steps, &mut f.st, &si, hide, &mut ops).map_err(|e| format!("CAiSFollow::Tick: {e}"))?;
                // SetAiBit2(close || hide) under GetAiAware() >= 2. STAND-IN, said: the alertness is taken in band 2 --
                // the follower's m_aware as every follower's first p line of the eight meets has it (0.599, its goal 0.4)
                // decays toward 0.4 and stays in band 2 (0.4 <= v < 0.6) unless SetAiAware's callers move it: the sense,
                // DoReaction, the shots (lane sense's, not run record-free)
                // (n50 WIP 39) through SetAiBit2's own test, on the mask after the load (InitAiBrain's JoinTeam(26) for a
                // Navy AI SEAL, `client::mzfree::loaded_team`): the squad's follow never holds m_aibit2
                let loaded = if team & 2 != 0 { team | 1 << 26 } else { team };
                let on = o.bit2 || o.bit2_direct;
                f.bit2 = Some(if std::env::var_os("N50_BIT2_RAW").is_some() { on } else { crate::aitask::ai_bit2(on, loaded) });
                if let Some(t) = o.speed {
                    f.speed = crate::follow::speed_factor(c.follow, t, false);
                }
            }
        }
        // CAiStateStack::Tick: the follow ran (AI_RUNNING): the stack's clock
        f.timer += dt;
    }
    // MasterSees' point (FollowMode's) as the Tick left the path and the goal
    see.point = follow_point(f, maps, ctl_goal.as_ref());
    // (lane n50) the hide point IS the controller's goal of kind 3 (`Ops::set_hide_goal`): refused only where they part
    let held = |g: &CtlGoal<'_>| {
        std::env::var_os("N50_NO_GOAL3").is_none()
            && f.goal.is_some_and(|(p, t)| g.goal.kind == 3 && g.goal.pos_valid && !g.goal.dir_valid && g.goal.pos == p && g.goal.tolerance == t)
    };
    if f.goal.is_some() && ctl_goal.as_ref().is_some_and(|g| (g.goal.pos_valid || g.goal.dir_valid) && !held(g)) {
        return Err("the follow's CreepTick: the controller's goal (ScanTick's SetGoalDir(1)) and the hide point at once (one m_goal in the game: not merged here)".into());
    }
    if alert_r {
        match f.goal {
            None => {
                if let Some(g) = creep_ctl(c, f, ctl_goal.as_mut(), body, dt) {
                    goal = g;
                }
            }
            Some((gp, tol)) => {
                let o = crate::ai::creep(c.ai, &creep_in(f, gp, tol, false), dt);
                if let Some(g) = o.goal {
                    goal = g;
                }
                if !o.pos_valid {
                    f.goal = None;
                }
            }
        }
    } else if f.st.m7c {
        // func_005FAE70's creep: CreepTick(dT, m_goal_pos_valid && MasterSees(f, ai, false))
        match f.goal {
            None => {
                // CSealCtrlAi::CreepTick on the controller's goal (none valid: StopThrottles(false)); a goal point there
                // is walked when the master sees (func_0056A130's line walk on m_goal: not written here)
                if ctl_goal.as_ref().is_some_and(|g| g.goal.pos_valid) {
                    return Err("the follow's creep (m_7c): a controller goal point (CreepTick's line walk when MasterSees) not written".into());
                }
                if let Some(g) = creep_ctl(c, f, ctl_goal.as_mut(), body, dt) {
                    goal = g;
                }
            }
            Some((gp, tol)) => {
                // MasterSees: an AI master answers true (its tests are the player's)
                let mut walk = !m.player || followtick::master_sees(&mut f.st, &see, false).map_err(|e| e.to_string())?;
                let mut valid = true;
                if walk {
                    // the line to the goal's cell walked (func_0056A130, a reach of 7.5); off the map or a walk
                    // refused -- blocked, or an entity met (mode 6, not 7) -- drops the walk and the goal point
                    let ok = match maps.location(gp) {
                        None => false,
                        Some(to) => {
                            hide_walk(c, maps, f, body, face, here, occupied, to, dt)?
                        }
                    };
                    if !ok {
                        walk = false;
                        valid = false;
                    }
                }
                if valid {
                    // the base CreepTick: the goal timer the creation's (never set here: infinite)
                    let o = crate::ai::creep(c.ai, &creep_in(f, gp, tol, walk), dt);
                    if let Some(g) = o.goal {
                        goal = g;
                    }
                    if !o.pos_valid {
                        f.goal = None;
                    }
                } else {
                    // the goal gone before the base ran: its goals as they were; ClearGoal
                    goal = f.thg;
                    f.goal = None;
                }
            }
        }
    } else if f.st.m7d {
        if !m.player || followtick::master_sees(&mut f.st, &see, true).map_err(|e| e.to_string())? {
            // PathFollowTick (the path's points last first: the next point the vector's end)
            if f.path.is_planning() {
                return Err("PathFollowTick on a planning path (the creep's walk) not written here".into());
            }
            let bit2 = f.bit2.ok_or("PathFollowTick: m_aibit2 (the turn's) not known")?;
            let tail: Vec<(u32, u8, u8)> = f.path.points.iter().rev().map(|p| (p.loc.word(), p.width as u8, p.flags as u8)).collect();
            let mut leg = f.leg.clone();
            leg.pos = body.pos;
            leg.face = face;
            leg.speed = f.speed;
            leg.thr = [f.thr[0], f.thr[1]];
            leg.stance = f.stance;
            leg.body_state = body.state;
            // (lane ai8) bit 1 m_navyseal: an enemy behind an AI master is none (its turn slowed in the low bands: corpseC
            // SEAL 7 at 994, thg -0.885 = 2 * (0.35 * (1 - m_speed) + m_speed))
            leg.bits = (if f.navy { 2 } else { 0 }) | if bit2 { 4 } else { 0 };
            let occ_idx = |_: usize| false;
            let _ = occ_idx;
            let map0 = maps.map(here.map).ok_or("the follower's map")?;
            // (lane ai8) the walk's cell index is the layer's (the runs'), not y * nx + x: the occupied cells were never
            // met (corpseC SEAL 5 at 1006: able2 on its line, the record's func_00558440 and StopThrottles(true))
            let occ = |i: usize| -> bool { map0.loc_of_index(i).is_some_and(occupied) };
            let noveh = std::cell::RefCell::new(std::collections::VecDeque::from(vec![u32::MAX; if al.vehicles == Some(0) { 256 } else { 0 }]));
            let live = std::cell::RefCell::new(crate::ai::LiveAlert { a: f.alert, mode: 6, clock: al.clock, k: al.k, me: al.me, at_cell: al.at_cell });
            let t = crate::ai::TickIn {
                leg,
                path_len: tail.len(),
                tail,
                here,
                map_loc: Some(here),
                restrained: Some(false),
                alert_rec: None,
                ai_state: 9,
                body_state: body.state,
                top_state: body.top_state,
                top_anim: body.top_anim,
                ladder_anims: c.ladder_anims,
                maps,
                occupied: &occ,
                vehicles: (al.vehicles == Some(0)).then_some(&noveh),
                ai_present: true,
                alert: None,
                dt,
                neg_last_refused: false,
                live: Some(&live),
            };
            let pts: Vec<Loc> = f.path.points.iter().rev().take(3).map(|p| p.loc).collect();
            let pft = crate::ai::path_follow_tick(c.ai, &t, dt);
            let before = f.alert;
            f.alert = live.borrow().a;
            if f.alert != before && trace() {
                eprintln!("[ai11] {} raise: {before:?} -> {:?}", al.me, f.alert);
            }
            match pft.map_err(|e| format!("PathFollowTick: {e} (at {here:?}, pos {:?}, the next points {pts:?})", body.pos))? {
                crate::ai::TickOut::Leg { out, popped, leg } => {
                    for _ in 0..popped {
                        f.path.pop_point();
                    }
                    if let Some((from, to, len)) = leg {
                        f.leg.leg_from = from;
                        f.leg.leg_to = to;
                        f.leg.leg_len = len;
                        // (lane n50) a leg the follow set is a leg set (gotoai's arms say so): bravo1's PURSUE at 1732
                        // deploys from the invalid cell over the leg its mode-6 follow left at 970
                        f.leg_set |= std::env::var_os("N50_FOLLOW_LEG_UNSET").is_none();
                    }
                    // the push: fv = m_fudge_velM (m_78c as CSealCtrlAi::Tick left it), fv.x += push, SetFudgeVelM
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
                    if crate::ai::StopLeg::apply(walked, &mut f.leg) && std::env::var_os("N50_FOLLOW_LEG_UNSET").is_none() {
                        f.leg_set = true;
                    }
                    // the path ran out: SetAiMode(1) inside the follow (state 9) is SetAiMode(6) -- the mode it is in, a
                    // no-op (CSealCtrlAi::SetAiMode's first test); StopThrottles(false)
                    let _ = mode1;
                    if !keep {
                        f.thr = [0.0; 4];
                    }
                }
            }
            f.st.m6c &= !2;
        } else {
            // the master does not see it: SetHideLook (true: CreepTick(dT, false), the AI-map collision on; false:
            // StopThrottles(false))
            let look_mode = ctl_look.as_ref().map(|(l, _)| l.mode);
            let done = hide_look(c, maps, f, here, team, m.fdir, look_mode)?;
            if done {
                f.st.m6c |= 2;
                hide = true;
                match f.goal {
                    None => {
                        if let Some(g) = creep_ctl(c, f, ctl_goal.as_mut(), body, dt) {
                            goal = g;
                        }
                    }
                    Some((gp, tol)) => {
                        let o = crate::ai::creep(c.ai, &creep_in(f, gp, tol, false), dt);
                        if let Some(g) = o.goal {
                            goal = g;
                        }
                    }
                }
            } else {
                f.thr = [0.0; 4];
            }
        }
    } else {
        // CreepTick(dT, false): (lane ai1) on the controller's goal -- Road2 behind Road1 turns to ScanTick's
        // SetGoalDir(1) the frame after the follow's push (cb-shoot-3 frame 35: thg[2] 2); none valid, StopThrottles
        if let Some(g) = creep_ctl(c, f, ctl_goal.as_mut(), body, dt) {
            goal = g;
        }
    }
    f.thg = goal;
    // (lane n50) the hide point dropped above (the base CreepTick's ClearGoal at its end, the walk refused) is the
    // controller's kind-3 goal dropped
    if f.goal.is_none()
        && std::env::var_os("N50_NO_GOAL3").is_none()
        && let Some(g) = ctl_goal.as_mut()
    {
        crate::goal::clear_goal(g.goal, 3);
    }
    // SetDoAiMapCollide(hide): the body's AI-map collision (not modelled by the body: said) -- the dispatch's, after
    // the alert tick's SetDoAiMapCollide(true); with no dispatch the tick's stands
    f.collide = if alert_r { alert_collide || f.collide } else { hide };
    // the ramp (CSealCtrlAi's throttles toward the goals)
    // (lane n47) the avoid pushed this frame: m_3f4 1 (SIGNAL_0's SetAiMode(1)), the avoidance on top
    let (rm, rs) = if pushed { (1, crate::stack::AVOID) } else { (6, crate::stack::FOLLOW) };
    let a = crate::ai::ApproachIn { mode: rm, state: rs, look_mode: 0, thr: f.thr, goal, thr3: f.thr[3] };
    f.thr = crate::ai::approach(c.ai, &a, dt);
    // PostTick: m_stance from the body's state, the asked stance once m_280 runs out (DoSetStance) -- (lane n50) after
    // the body's frame (`post_tick_stance`): CSealCtrlAi::PostTick runs after every PreTick and Tick, so
    // GetStanceFromState reads m_state as THIS frame's UpdateStance left it (the stand or crouch the last DoSetStance
    // asked, taken or refused -- p11-dive-hf 1155/1156: SEAL 5's crouch taken, ours read the frame start's stand and
    // asked again; 1167: SEAL 4's refused by func_00552EC0). Control N50_NO_POST_DUE=1: on the frame start's state here
    let stance = f.posttick_stance.take();
    f.post_due = Some(PostDue { dt, here, stack_m10: al.stack_m10, target_seen: al.target_seen });
    if std::env::var_os("N50_NO_POST_DUE").is_some() {
        post_tick_stance(f, maps, body.state)?;
    }
    Ok(Out { thr: f.thr, stance, step: f.st.step, fudge_m: tick_fudge(6, fudge), fudge_w: fudge_w.unwrap_or([0.0; 3]) })
}

/// (lane n50) What PostTick's stance step reads that `frame` knew: its dT, m_mapLocValid, func_00562C80's words.
#[derive(Clone, Copy, Debug)]
pub struct PostDue {
    pub dt: f32,
    pub here: Loc,
    pub stack_m10: Option<u32>,
    pub target_seen: Option<bool>,
}

/// (lane n50) CSealCtrlAi::PostTick's stance step on the body's m_state after its frame: m_stance from the state
/// (GetStanceFromState), then once m_280 runs out DoSetStance(m_stance_asked) (OVL2 0x562B70): prone only where
/// func_00562C80 allows it, else a crouch; the stance kept, the asked one dropped (STANCE_NONE), m_280 0, the body's
/// desired state set -- handed to the next frame's body (`posttick_stance`). Nothing due: nothing done.
pub fn post_tick_stance(f: &mut Follower, maps: &AiMaps, state: i32) -> Result<(), String> {
    let Some(d) = f.post_due.take() else { return Ok(()) };
    f.stance = match state {
        0..=2 => state,
        _ => f.stance,
    };
    if f.stance != f.asked && f.asked != -1 {
        f.m280 -= d.dt;
        if f.m280 < 0.0 {
            let mut s = f.asked;
            if s == 2 && !prone_room_at(maps, d.here, d.stack_m10, d.target_seen)? {
                s = 1;
            }
            f.m280 = 0.0;
            f.stance = s;
            f.asked = -1;
            f.posttick_stance = Some(s);
        }
    }
    Ok(())
}

/// (lane n46) The fudge velocity the body's ComputeNextPosition reads: CSealCtrlAi::Tick, at the head of the body's
/// Tick, runs FudgeDecay on m_780/m_78c/m_798 and sets `m_fudge_velM = m_78c` (and velW, velR) unless the AI mode
/// `m_3f4` is 5 -- and nothing on these paths writes m_78c (zero), so what PreTick's SetFudgeVelM left (PathFollowTick's
/// push back onto the leg) never reaches the body outside mode 5. cb-shoot-3's SEAL 4 at 1039: the record's `g` line
/// fv (5, 0, 0), its `b` line velM.x -4.8678 with none of it (ours 0.1322 with it). Lane ai8 settled the velW twin.
pub(crate) fn tick_fudge(mode: u8, pushed: [f32; 3]) -> [f32; 3] {
    if mode == 5 { pushed } else { [0.0; 3] }
}
