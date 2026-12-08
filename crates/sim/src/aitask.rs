//! Lane ai3: the AI's ZAnim task commands (gamez/zseal/seal_tasks.cpp, `CSealCtrlAi::RegisterCommands`' set, ids
//! 0x201.. in its order) run on the command's own block, for the mission's walk with no record.
//!
//! Each command is the decomp's Begin / Tick / End: its answer to the walk (done, the dT left) and the block's
//! words it writes (a TASK_ENT found by name keeps the entity's id; HOLD's timer) are computed here. What a
//! command does to the SEAL's AI goes to the SEAL's [`Ctl`] -- the controller's words the commands touch
//! (`m_3f4`/`m_3f5`/`m_3f8`, the sleep bits at 0x264, `m_debug`, the state stack) -- and where a command needs a
//! part of the controller this side does not compute record-free (CSealCtrlAi::SetAiMode's top test, the path's
//! deploy, a unit's IssueCommand, AnimSignal into a state) the CONTROLLER is refused (`Ctl::refused`, the first
//! reason kept), never the walk: the walk's answer does not read it. A command whose ANSWER reads a part not
//! computed (INSTATE on a stack not known) is refused as a whole (`Err`): the anim holds there.
//!
//! Held to rec24a (`tests/aitask_record.rs`): every such command's `[fe] C` (done) and `[fe] R` (the dT left,
//! the block's words after the tick) by the record's block before the tick, and the SEAL's controller after
//! (the `[ai] <id> p` line's mode and bits).

/// The ai set's command names in `RegisterCommands`' order (AddCmd: id 0x201 + place).
pub const NAMES: [&str; 34] = [
    "COMM", "CREATE", "DEBUG", "DRAIN", "EVENT", "FIREMODE", "FIREWEAPON", "GOTO", "GROUP", "HOLD", "INSTATE", "INVIEW", "LOOKAT", "MACRO", "MAP",
    "MOVE", "PAINT", "PARAM", "PURSUE", "ANIMATE", "INRANGE", "INREGION", "SELECT", "SETMODE", "SETANIMSET", "SIGNAL", "SOUND", "STANCE", "STATE",
    "STOPALL", "TEAM", "TURRET", "VALVE", "WAIT",
];
pub const COMM: u16 = 0x201;
pub const GROUP: u16 = 0x209;
pub const DEBUG: u16 = 0x203;
pub const GOTO: u16 = 0x208;
pub const HOLD: u16 = 0x20A;
pub const INSTATE: u16 = 0x20B;
pub const LOOKAT: u16 = 0x20D;
pub const PARAM: u16 = 0x212;
pub const ANIMATE: u16 = 0x214;
pub const SELECT: u16 = 0x217;
pub const SETMODE: u16 = 0x218;
pub const SIGNAL: u16 = 0x21A;
pub const PAINT: u16 = 0x211;
pub const SETANIMSET: u16 = 0x219;
pub const SOUND: u16 = 0x21B;
pub const STANCE: u16 = 0x21C;
pub const STATE: u16 = 0x21D;

/// A command's name by id (`None`: not the ai set's).
pub fn name(ty: u16) -> Option<&'static str> {
    (ty >> 8 == 2 && ty & 0xFF != 0).then(|| NAMES.get((ty & 0xFF) as usize - 1).copied()).flatten()
}

/// The commands this module runs (Begin/Tick/End as the decomp's).
pub fn runs(ty: u16) -> bool {
    matches!(ty, COMM | DEBUG | HOLD | INSTATE | SETMODE | SIGNAL | GOTO | ANIMATE | PARAM | LOOKAT | SETANIMSET | SOUND | STATE | PAINT | STANCE)
}

/// Lane ai5: an ai::GROUP's Begin this side does not run (CTGroup::Begin: CAiGroup::AddMember on each SEAL its block
/// names, each one's SetGroup(this) when its PushAiState(AI_STATE_HOLD) succeeds): every AI's InGroup is not known
/// from then on ([`Ctl::group`] `None`) -- the names are not read here, so none is assumed out of it.
pub fn group_unrun(h: &mut dyn Host) {
    for s in 0..h.seal_count() {
        if let Some(c) = h.ctl(s) {
            c.group = None;
        }
    }
}

/// The constant the commands read from OVL2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Consts {
    /// data_00650098: the mode 1 glance's start (SetAiMode(1)'s m_3fc)
    pub glance: f32,
    /// AnimTypes' CQB, PistolCQB, CQBVictimFallBackwards, CQBVictimFallForwards (OVL1 0x3DEE20.., registered at
    /// run time: the kit's type table) -- `None`: ANIMATE's played anim's kind is not known (its controller refused)
    pub cqb: Option<[i32; 4]>,
    /// negative controls (each one breaks a rule the record holds; none by default)
    pub neg: Neg,
    /// lane ai7: data_00650B80, the waits before a higher alertness shows in a script (by band: CAiSScript::Tick)
    pub script_waits: Option<[f32; 5]>,
    /// lane aistate: data_0064FE48 (the fixed courage, 42: SetRange6F4 / func_00570D60 leave a courage of it alone) and
    /// data_00650030 (m_courage's DecayTick rate)
    pub courage: Option<(f32, f32)>,
    /// lane aibody11: func_00572240's and Tick's under-fire data (data_0064FDD8, data_0064FDF0, data_0064FE48,
    /// data_00650058) and data_0064FDE8 (Tick's SHOTAT push: m_underfire past it), data_0064FDE0 (OnWeaponEvent's scale)
    pub under: Option<(crate::shotat::UnderK, f32, f32)>,
    /// (lane aibody15) CSealCtrlAi::Tick's flee test: data_0064FE40 (the courage that makes the test the target's
    /// range), data_00650060 (the threat's limit per courage), data_00650028 (m_targetThreat's DecayTick rate)
    pub flee: Option<(f32, f32, f32)>,
    /// lane aistate2: data_0064FE60, the difficulty table (`float [8][8]`, by data_0066AFD8: column 0 the follow's,
    /// 1, 3 target_delay's scale, 4 visual_sens's, 5 SetAiAware's -1 delay, 7 the view range's)
    pub difficulty_table: Option<[[f32; 8]; 8]>,
    /// lane aistate2: data_0066AFD8 -- InitAi's (seal_ai.cpp): the `ai_difficulty` valve's value saturated to 0..7, or
    /// 1 with no such valve ([`Consts::with_difficulty`])
    pub difficulty: i32,
    /// lane aistate3: data_0066AD00, the anim kinds of the AI's weapon kinds 0-6 (InitAi's: 0, FindAnimKind of "bored02",
    /// "bored02", "bored03", "suspicious", "ready", "conversation" -- [`Consts::with_kinds`]); `None`: not read (func_005605A0
    /// refuses)
    pub kinds: Option<[i32; 7]>,
    /// lane aistate3: data_00650020, the speed's floor (func_00570F90's `_saturate` low bound)
    pub speed_lo: Option<f32>,
    /// lane aistate3: data_0064FC68 (0.1, a world unit in cells: ai::STATE's follow offset)
    pub cell: f32,
    /// (lane aibody16) the look's constants (`sim::scan::Consts::look`): ai::LOOKAT's look and its End's ClearLook(3) on
    /// the carried words; `None`: those refuse as before
    pub look: Option<crate::goal::LookConsts>,
}

/// Negative controls: each leaves one rule out, so a test holding the commands to a record can show it parts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Neg {
    /// SETMODE's mode 0 never puts the AI to sleep
    pub setmode_no_sleep: bool,
    /// DEBUG, COMM and SIGNAL leave dT as it came
    pub dt_kept: bool,
    /// a TASK_ENT found by name keeps its type 1 (not rewritten to look up by id)
    pub ent_no_write: bool,
    /// HOLD's timer not run down
    pub hold_no_rundown: bool,
    /// INSTATE's whole-stack flag ignored (the top tested)
    pub instate_top_only: bool,
    /// ANIMATE's blocking ignored (the second wait at once)
    pub animate_no_block: bool,
    /// GOTO's route test ignored (done at once)
    pub goto_path_ignored: bool,
    /// LOOKAT's look mode ignored (the look always taken)
    pub lookat_mode_ignored: bool,
    /// STANCE's timer not run down
    pub stance_no_rundown: bool,
    /// COMM 27/28: the unit's IssueCommand left out (the controllers woken or put to sleep once)
    pub comm_unit_skipped: bool,
    /// lane aistate3: SETANIMSET's func_005605A0 not run (the body's weapon kind and the speed left as they were; the
    /// controller refused)
    pub weapon_kind_unrun: bool,
    /// lane aistate3: ai::STATE not run (the controller refused, its stack and mode left)
    pub state_unrun: bool,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let b = zsealetc.at(0x0065_0098, 4)?;
        Some(Consts {
            glance: f32::from_le_bytes(b.try_into().ok()?),
            cqb: None,
            look: None,
            neg: Neg::default(),
            script_waits: crate::script::waits(zsealetc),
            courage: (|| {
                let f = |a: u32| zsealetc.at(a, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes);
                Some((f(0x0064_FE48)?, f(0x0065_0030)?))
            })(),
            flee: (|| {
                let f = |a: u32| zsealetc.at(a, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes);
                Some((f(0x0064_FE40)?, f(0x0065_0060)?, f(0x0065_0028)?))
            })(),
            under: (|| {
                let f = |a: u32| zsealetc.at(a, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes);
                Some((crate::shotat::UnderK::new(zsealetc)?, f(0x0064_FDE8)?, f(0x0064_FDE0)?))
            })(),
            difficulty_table: (|| {
                let b = zsealetc.at(0x0064_FE60, 256)?;
                let mut t = [[0f32; 8]; 8];
                for (i, w) in b.chunks_exact(4).enumerate() {
                    t[i / 8][i % 8] = f32::from_le_bytes(w.try_into().ok()?);
                }
                Some(t)
            })(),
            difficulty: 1,
            kinds: None,
            speed_lo: zsealetc.at(0x0065_0020, 4).and_then(|b| b.try_into().ok()).map(f32::from_le_bytes),
            cell: f32::from_le_bytes(zsealetc.at(0x0064_FC68, 4)?.try_into().ok()?),
        })
    }

    /// InitAi's data_0066AD00 (seal_ai.cpp): [0] = 0, [2] = FindAnimKind("bored02"), [3] = FindAnimKind("bored03"),
    /// [1] = [2], [4] "suspicious", [5] "ready", [6] "conversation" (-1 for a name the sets lack).
    pub fn with_kinds(mut self, sets: &gamez::animset::AnimSets) -> Consts {
        let k = |n: &[u8]| sets.find_kind(n);
        let b2 = k(b"bored02");
        self.kinds = Some([0, b2, b2, k(b"bored03"), k(b"suspicious"), k(b"ready"), k(b"conversation")]);
        self
    }

    /// InitAi's data_0066AFD8 from the `ai_difficulty` valve (`None`: no such valve -- 1); `_saturate(.., 0, 7)`.
    pub fn with_difficulty(mut self, valve: Option<i32>) -> Consts {
        self.difficulty = valve.map_or(1, |v| v.clamp(0, 7));
        self
    }

    /// data_0064FE60[data_0066AFD8][5]: SetAiAware's delay for a -1 time.
    pub fn aware_delay(&self) -> Option<f32> {
        self.difficulty_table.map(|t| t[self.difficulty as usize][5])
    }

    /// The CQB anim types from the kit's type table (`sim::kit::item_variants`).
    pub fn with_types(mut self, types: &std::collections::HashMap<String, i32>) -> Consts {
        let t = |n: &str| types.get(n).copied();
        self.cqb = (|| Some([t("CQB")?, t("PistolCQB")?, t("CQBVictimFallBackwards")?, t("CQBVictimFallForwards")?]))();
        self
    }
}

/// What a command asked of the SEAL's AI that this side records rather than runs (the AI's own tick consumes
/// them; each one refuses the controller until something runs it).
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// (lane aibody25) CAiSScript::OnSignal(2)'s `m_78 = m_animset; BindAnimSet(m_530, false)` (AiBit6 clear: CTMacro
    /// not run) -- the host's: the body's set kept aside and its m_530 bound
    ScriptSetAside,
    /// (lane aibody25) CAiSScript::OnSignal(3)'s `if (m_78) BindAnimSet(m_78, false)` on a live SEAL, m_78 0
    ScriptSetBack,
    /// CAiState::Signal(&m_stateStack, sig) (SetSleeping's 5 and 6): lane ai6 -- its own-stack part on a state
    /// on top (OVL2 0x5F6FA0: the SEAL's m_signalled -- and, squad mode 2, its leader's --, SetTrigger(false)
    /// twice, SetDesiredStance(2, 0, true): the body's m_desiredStance 2, the stance timer 0); the top state's
    /// OnSignal is [`Effect::NodeActive`] or nothing (the follow's)
    StackSignal(i32),
    /// lane ai6: the SEAL's node set active or not (CAiSSuspended::OnSignal(6): node->SetActive(false) -- a
    /// suspended SEAL woken stays out of the world)
    NodeActive(bool),
    /// CSealCtrlAi::AnimSignal(the running anim, signal) (ai::SIGNAL)
    AnimSignal { anim: String, signal: i32 },
    /// CSealUnit::GetUnitByTeam(team)->IssueCommand(seal, cmd) (ai::COMM)
    Command { team: u32, cmd: u16 },
    /// ai::GOTO's move (func_005DB8F0): SetRoute through the cells (or func_00562A10's teleport to the last), the
    /// speed (func_00570F90), mode 3, the stance by the alert, the look cleared
    Route { cells: Vec<u32>, teleport: bool, speed: f32 },
    /// ai::GOTO's End: func_005628F0 (the route given up)
    RouteEnd,
    /// lane aigoto: SetAiMode(3)'s func_0056C080(this, &m_path, &CAiMapLoc::invalid) -- the leg deployed on the host's
    /// path (`sim::gotoai::deploy`); the host makes it before the controller's next frame (nothing between reads it)
    Deploy,
    /// ai::ANIMATE's anim (func_00588BC0, or the CQB victim's fall), on the SEAL's body; `stance` the block's byte 0x21
    /// (11: the body's own m_state) -- the push and its `type != top->m_animType` test are the body's (lane aibody19:
    /// after its PreTick, before its Tick -- the scheduler's anims at 3.0 between entity_pre_tick and entity_tick)
    PlayAnim { anim: i32, cqb: Option<bool>, stance: u8 },
    /// ai::ANIMATE's End: m_desiredState = 0
    DesiredStateClear,
    /// ai::LOOKAT: SetLookPosW / SetLookDirW(AIL_EVENT, ..) taken, with the task's rate, flags and timer
    Look { kind: u8, dir: u8, rate: f32, flags: u16, timer: f32 },
    /// ai::LOOKAT's End: ClearLook(3)
    LookClear,
    /// ai::PARAM's set (TEST_SET): the parameter and its value's word
    Param { which: u16, value: u32 },
    /// ai::SETANIMSET: func_005605A0(ai, 1) (`set` None), or func_0058C4B0 with the set's name
    AnimSet { set: Option<Vec<u8>>, keep: bool },
    /// ai::SETANIMSET's func_005605A0: the weapon kind drawn (2 or 3)
    WeaponKind(u8),
    /// lane aistate3: func_0058C5D0(seal, w) -> func_0057D710 on the SEAL's body (`sim::aipose::take_weapon_kind`):
    /// m_weapon_id = w, each blend's representative's script looked up again, the parts saved, the interpolations the
    /// top's blend-in -- the body's side, the host's to make before the body's next tick ([`Ctl::weapon`] already w).
    /// lane aibody6: with the PickVariant draws its lookups took from the game's stream at the call ([`Ctl::draw_takes`];
    /// `None` not drawn: no [`Ctl::take_plan`])
    TakeWeapon(i32, Option<Vec<i32>>),
    /// (lane ai4) a [`Effect::TakeWeapon`] CSealCtrlAi::Tick's alertness band asked (func_005604C0/func_005604D0 ->
    /// func_0058C5D0 -> func_0057D710): the body's Tick runs ctrl->Tick at its head, so its GetScript draws come after
    /// that SEAL's ScanTick, on the body as its PreTick left it -- the host draws and takes it there
    TickTake(i32),
    /// (lane n50) func_005604C0's func_005605A0(kind 1) out of a group (CSealCtrlAi::Tick's band 0): `(float)rand() *
    /// 4.656613e-10f <= 0.5` picks kind 2, else 3, then the kind's take -- drawn where [`Effect::TickTake`] is (the
    /// body's Tick, ctrl->Tick at its head); the host draws and calls [`Ctl::kind1_drawn`]
    TickKind1,
    /// lane aibody9: CAiSFollow::OnSignal(2 or 3) on the host's follow words -- 2: the path's m_20 bit 0 off,
    /// SetDoAiMapCollide(true), m_master 0 (and the CAiState::Signal SIGNAL_2 part's SetAiBit2(false)); 3: the path's
    /// m_20 bit 0 on (SetFlags(1, 0)), UpdatePhase(0), SetDoAiMapCollide(false), m_master 0. The modes are the
    /// controller's ([`Ctl::mode`])
    FollowSignal(i32),
    /// lane aibody9: CSealCtrlAi::StopThrottles(false) (seal_ai.cpp OVL2 0x567840: SetThrottle 0-3 to 0 and m_throttle[0..4]
    /// zeroed) -- CAiSSuspended::OnSignal(0)'s, on the host's throttle words
    StopThrottles,
    /// lane aibody9: CZSealBody::TeleportTo(&m_matrix) (seal.cpp 0x546CF0: ResetAltitude, m_last_altitude at the place
    /// with the normal up and no polygon, the snake path cleared; CEntity::TeleportTo: the velocities zeroed, the matrix,
    /// the quaternion from it, UpdatePosW, UpdateAiMapLoc) -- CAiSSuspended::OnSignal(1)'s, on the host's body
    Teleport([f32; 16]),
    /// lane aibody9: func_005F6350(3)'s SetStanceDelayed(stance, -1) (a draw for the delay when it asks) and
    /// SetAiBit2(bit2) on the host's stance words (as [`Host::stance_restore`])
    StanceRestore(i32, bool),
    /// lane aistate3: func_00270BE0(anim, 0) (CZAnim::Pause, no chain): the script's anim paused while a state covers it
    /// (CAiSScript::OnSignal(2)); the host makes it at once (the walk stops at it)
    AnimPause(usize),
    /// lane aigoto2: func_002709B0(anim, 0) (CZAnim's resume, no chain): CAiSScript::OnSignal(3)'s, the script's anim
    /// going on once the state covering it is popped
    AnimResume(usize),
    /// lane aistate3: ai::STATE's follow set up -- func_005FD010 (SetFollowMaster(master): the master's follower count and
    /// its snake path's update, the state's m_master) and SetOffset(cells)
    FollowMaster { master: usize, cells: [i32; 2] },
    /// ai::STANCE's Begin (SetStance, SetDesiredStance) and End (back unless timeless or prone)
    Stance { stance: i32, peek: i32 },
    StanceEnd,
    /// lane aibody6: what ai::STANCE's Begin left on the SEAL's body -- DoSetStance's `m_desiredState` (`None`: unchanged,
    /// the stance already the AI's or one with no state) and SetDesiredStance's `m_desiredStance` (the peek side; the
    /// stance timer infinite) -- the host's to write before the body's next tick
    BodyStance { state: Option<i32>, peek: i32 },
    /// lane ai24: the pursuit's SetStance on an enemy -- DoSetStance's `m_desiredState` alone (the peek left)
    BodyState(i32),
    /// lane ai24: SetSprayTimer(t) acting (an item firing fully automatic, not mode 2): the body's SetWeaponState(1) and
    /// SetAimDirR(unit -z, false), the attack words' m_spraytimer -- the viewer's
    Spray(f32),
    /// ai::STATE: the AI's stack pushed or popped (CTState's kinds)
    State { kind: u16, state: u16 },
    /// ai::SOUND: a sound of the task's (its name) played at the SEAL (`plays`: None where the alertness test is
    /// not known)
    Sound { name: Vec<u8>, plays: Option<bool> },
    /// Lane ai7: a sequence call the script state makes on its anim (m_58, the host's anim index) by name --
    /// CZAnim::PauseSequence / ResumeSequence / StopSequence / ActivateSequence (CZAnimMain's by name: the first
    /// sequence of the name, Pause only a running one, Activate only one not running, Stop clears the pause and
    /// stops a running one). The host makes it at once (the state's call returns before anything else reads it).
    Seq { anim: usize, op: SeqOp, name: String },
    /// Lane ai7: func_00555820(ai, keep): the AI's route path cleared, a route in state 1/2 to 2 (keep) or none.
    /// A route set on this side has already refused the controller (GOTO's `Route`), so here it clears nothing.
    RouteClear(bool),
    /// Lane aibody11: func_005558D0 (the script's SIGNAL_2 with m_bit3): the AI's path kept in m_route
    /// (`gotoai::route_save`) -- the host's path.
    RouteSave,
    /// Lane aibody11: the script's SIGNAL_3 with m_bit3: for a live SEAL func_005558A0 (the route given back:
    /// `gotoai::route_give_back`), for a dead one func_00555820(ai, 0) -- the host knows the body.
    RouteGiveBack,
    /// Lane aibody12: CZSealBody::SetWeaponState(state) on the AI's body (CAiSReload's step 0: 2) -- the host's, before
    /// the body's next tick
    WeaponState(u32),
    /// Lane aibody12: CZKit::Reload on the AI's body's kit (CAiSReload's Virtual14) -- the host's, before the body's
    /// next tick
    KitReload,
    /// (lane aibody15) func_00571010(ai, func_00609530(kind), pri, state) past its band test: func_00609530's draw (the
    /// mission's, taken where the game takes it; `None` for a list of one) and func_00571150 on the body -- the host's,
    /// which writes the word ([`Ctl::sound`]) by its answer
    OrderAnim { draw: Option<i32>, kind: u8, pri: u32, band: i32, state: i32 },
}

/// Lane ai7: the sequence calls of [`Effect::Seq`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqOp {
    Pause,
    Resume,
    Stop,
    Activate,
}

/// `sealai::get_aiseq` (OVL2 0x575210): the sequence an alertness band starts.
pub fn aiseq(i: i32) -> &'static str {
    match i {
        0 => "on_aware0",
        1 => "on_aware1",
        2 => "on_aware2",
        3 => "on_aware3",
        4 => "on_aware4",
        _ => "on_awareX",
    }
}

/// Lane ai7: the script state's words (CAiSScript, ai/seal_aistate.cpp) -- the one ActivateEx(1, push) put on the
/// stack at the mission's start.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Script {
    /// the words `sim::script` holds to the records (hold, held once, m_mode, m_seq, m_5f, m_60, a response name,
    /// m_flags)
    pub f: crate::script::Full,
    /// m_58: the anim it plays (`<name>_start`, the host's anim index); `None`: 0
    pub anim: Option<usize>,
    /// m_active (SetActive)
    pub active: bool,
    /// m_bit3 (func_005F3FC0's; the Tick clears it on a band's new sequence)
    pub bit3: bool,
    /// m_animset != 0: the SEAL's set kept on a rise from 0 to 1 (the body's, not this side's: refused)
    pub animset: bool,
    /// lane aigoto2: CAiSScript::OnSignal(2)'s m_mode_saved (m_3f4 as a push covered it)
    pub mode_saved: Option<u8>,
    /// lane aigoto2: func_005F6350(2)'s saves on the covered state (its +0x4A..+0x50 words)
    pub covered: Option<Covered>,
}

/// Lane aigoto2: what func_005F6350 (OVL2, disassembled: the state's signal handed on) keeps on a state SIGNAL_2
/// covers -- the AI's m_stance (0x278, four bits), m_aibit2, m_3f4 (the mode, four bits) and m_speed (0x1C4) -- and
/// gives back at SIGNAL_3: SetStanceDelayed(stance, -1), SetAiBit2(bit2), SetAiMode(mode), func_00570F90(speed).
/// (Its word at +0x50, the SEAL's m_mapLocValid packed, is written and never read back.) `None`: the host's stance
/// words not kept when the push ran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Covered {
    pub stance: Option<i32>,
    pub bit2: Option<bool>,
    pub mode: u8,
    pub speed: f32,
}

/// Lane ai7: what the script's frame reads outside its words (the host's answers; `None` where not computed).
pub struct ScriptIn<'a> {
    /// CZAnim::Running of m_58 (the state running, or a particle source still going)
    pub running: Option<bool>,
    /// GetAiAware and m_5c8 (the time since the band changed): the AI's alertness
    pub aware: Option<(i32, f32)>,
    /// CZAnim::SequenceExists / SequenceRunning on m_58 by name
    pub exists: &'a dyn Fn(&str) -> bool,
    /// CAiState::m_dT (the state's frame time)
    pub dt: f32,
}

/// The AI controller's words the task commands read and write (CSealCtrlAi's).
#[derive(Clone, Debug, PartialEq)]
pub struct Ctl {
    /// m_3f4, m_3f5 (the mode before, RestoreAiMode's), m_3f8
    pub mode: u8,
    pub mode_prev: u8,
    pub m_3f8: u32,
    /// m_3fc (SetAiMode(1) sets it; `None`: not set by a command)
    pub m_3fc: Option<f32>,
    /// 0x264's bit 8 (asleep) and bit 9 (dozing)
    pub asleep: bool,
    pub snoozing: bool,
    /// m_has_respawned
    pub has_respawned: bool,
    pub debug: bool,
    /// the throttles put to rest (and zeroed for modes 2 and 6) by SetAiMode: their last such order
    pub throttles_rest: Option<bool>,
    /// the state stack (`None`: not computed record-free -- INSTATE refuses)
    pub stack: Option<crate::stack::Stack>,
    /// SetSleeping's entity bits: the node active, in the target lists, the player checks, the altitude
    pub entity_on: bool,
    /// m_look_mode (`None`: not known -- LOOKAT's look refuses the walk)
    pub look_mode: Option<u8>,
    /// (lane ai28) CSealCtrl's look and scan words (m_look_*: seal_look.cpp's CSealLook view) carried live --
    /// InitAiBrain's ClearLook(AIL_ALL) (`mstart::made`'s brain look) on; `None`: not carried. Kept with `look_mode`
    /// (its `mode`) by [`Ctl::look_set`].
    pub look: Option<crate::goal::Look>,
    /// lane aibody18: EventTick's look asked this frame (SetLookPosW(5) at the own event's place): the sensing pass
    /// decides it, PreTick's target look runs first in the game (CSealCtrlAi::PreTick: the target's look, then
    /// SensorPreTick's EventTick), so the caller applies it right after that one (`None`: none asked)
    pub event_look: Option<[f32; 3]>,
    /// Lane ai5: InGroup (`m_group != 0`, ai_group.cpp 0x60E6E0): the constructor's SetGroup(0) leaves it false;
    /// only ai::GROUP's Begin (CTGroup::Begin -> CAiGroup::AddMember -> SetGroup(this), not run here: the walk
    /// refuses it, [`group_unrun`]) puts an AI in one, and RemoveMember / the death's SetGroup(0) take it out.
    /// `None`: not known (a GROUP named the SEAL)
    pub group: Option<bool>,
    /// the parameters ai::PARAM set (AI_PARAM -> the value's word)
    pub params: std::collections::BTreeMap<u16, u32>,
    /// the effects queued for the AI's own tick
    pub effects: Vec<Effect>,
    /// the first thing asked of this controller that this side does not compute: from then on its words
    /// are not the game's
    pub refused: Option<String>,
    /// lane ai7: the script state's words, while the stack holds the one [`Ctl::push_script`] put there
    pub script: Option<Script>,
    /// lane aistate: m_aware (with m_awareTimer/m_awarePending, m_5c4, m_5c8) -- the constructor's zeros
    pub aware: crate::aware::Aware,
    /// m_aiParams (the entry's ai_params merged over the type's: InitAiBrain's Merge; `None`: not read -- the decay
    /// refuses). The difficulty's scalings (target_delay, visual_sens) are not applied: nothing here reads them.
    pub ai_params: Option<gamez::chars::AiParams>,
    /// lane sense4: InitAiBrain's view (SetViewFOV / SetViewRange: [`crate::sense::init_view`], its params replacing
    /// `ai_params` -- the difficulty's scalings and the Navy SEAL's overrides applied); `None`: not set up
    pub view: Option<crate::sense::View>,
    /// m_courage (InitAiBrain's SetRange6F4(m_aiParams.courage); `None`: not set up)
    pub courage: Option<crate::aware::Decay>,
    /// (lane aibody15) m_targetThreat (SensorTick's sides' threat its goal, DecayTick'd in Tick; LINEAR, the constructor's
    /// zeros); `None` once a SensorTick's goal was not computed
    pub target_threat: Option<crate::aware::Decay>,
    /// (lane aibody15) m_aibit7 (fleeing: the flee test set it)
    pub fleeing: bool,
    /// lane aibody11: m_underfire (the CAiDecay at 0x718: the constructor's and InitAiBrain's zeros), m_724 (the last
    /// alert's GetTargetPosW) and m_730 (its id; None the invalid id) -- func_00572240's words
    pub underfire: crate::aware::Decay,
    pub m724: [f32; 3],
    pub m730: Option<u32>,
    /// lane aistate2: the body's anim set moved off the one it was made with (m_530, func_0058C600's bind) -- an
    /// ai::SETANIMSET's func_0058C4B0 ran on it (it may rewrite m_530 too, seal_tasks.cpp's keep): the script's pop
    /// then rebinds a set this side does not know, and refuses
    pub animset_moved: bool,
    /// lane aistate3: m_768 (the speed factor last asked: func_00570F90's `t`; the constructor's 1.0)
    pub m_768: f32,
    /// lane aistate3: m_speed (0x1C4: m_768 held between data_00650020 and 1, or 0.12 while the body holds a bored kind;
    /// the constructor's 1.0)
    pub speed: f32,
    /// lane aistate3: the body's m_weapon_id as the AI's calls left it (CZSealBody's constructor's 0; only func_0057D710
    /// writes it, through func_005605A0 -- every caller of which is the AI's)
    pub weapon: i32,
    /// lane aistate3: the alert valve's band (m_valve[2], the last AlertBand Tick set; 0 as made)
    pub alert_band: u8,
    /// lane aigoto: m_weapon_kind (0x76C: the kind func_005604D0 kept before a band's weapon; the constructor never
    /// writes it -- `None` until a func_005604D0 takes a weapon)
    pub weapon_kind_kept: Option<u8>,
    /// lane aistate3: m_follow_master as an ai::STATE push set it (`None`: none set by a command -- a Navy SEAL's creation
    /// FOLLOW follows the player)
    pub follow_master: Option<usize>,
    /// lane aigoto2: CTState's SetOffset(cells) after the push (the follow's m_5c: its formation slot replaced)
    pub follow_cells: Option<[i32; 2]>,
    /// Lane ai20: the goal (m_goal_type, the point and the direction: CSealCtrl's constructor zeroes them, InitParams
    /// seal_control.cpp 95-99) as the live writers leave it: the own-stack signals 0-3's ClearGoal(GOAL_NONE)
    /// ([`Ctl::own_signal_goal`]), AttackTick's let-go ClearGoal(GOAL_SHOOT) and its aim's SetGoalDir(4). The writers
    /// not run live -- ScanTick's SetGoalDir(1), the move's SetGoalPos/Dir(3) and its direct drops of the valid flags,
    /// the creep's ClearGoal(1), func_0056BEF0's ClearGoal(3) -- set kinds of 4 or under, so the one read made live,
    /// the cone's `kind > 4` ([`crate::goal::High`]), is the game's while no writer of kind 5 or 6 can have run
    /// ([`Ctl::goal_above4`]); the other words are not the game's and nothing live reads them.
    pub goal: crate::goal::Goal,
    /// lane ai22: the target state's words (`CAiSTarget`) while it is on the stack ([`Ctl::push_target`])
    pub starget: Option<crate::starget::STarget>,
    /// lane ai23: the plan (`CAiSPlan`, 24) on the target state's own stack (its step 0's func_005F0990 / 0B30)
    pub splan: Option<crate::splan::Plan>,
    /// lane ai24: the pursuit's words (CAiSPursue), while it is on the stack
    pub spursue: Option<crate::pursue::Live>,
    /// lane ai27: the rush's words (CAiSRush, 29) while it is on the stack, and func_005F6350(2)'s saves while a state
    /// covers it
    pub srush: Option<crate::rush::Rush>,
    pub rush_covered: Option<Covered>,
    /// lane aibody12: the reload's words (CAiSReload, 20) while it is on the stack ([`Ctl::push_reload`]); the target's
    /// or pursuit's func_005F6350(2) saves while the reload covers it; the covered target's own plan (its own stack,
    /// not ticked while covered) kept aside while the reload's hide plan takes [`Ctl::splan`]
    pub sreload: Option<crate::sreload::SReload>,
    /// (lane aibody14) CAiSShotAt's words once CSealCtrlAi::Tick pushed it (`sim::shotat`)
    pub sshotat: Option<crate::shotat::ShotAt>,
    /// (lane n47) AI_STATE_AVOID's words (`crate::avoid::Avoid`): a follower's func_00556370 push over its follow
    pub savoid: Option<crate::avoid::Avoid>,
    /// (lane n48) the glance counts at 0x284 (`crate::glance::Table`, SEAL_AI_PARAMS's constructor's): func_00558640's
    pub glance: crate::glance::Table,
    /// (lane aibody15) m_sound, m_sound_time, m_sound_priority (0x75C-0x764): the anim func_00571010 made, read by
    /// func_005712F0 (the ramp's hold at PreTick's end)
    pub sound: crate::hold::Word,
    pub tp_covered: Option<Covered>,
    pub covered_plan: Option<crate::splan::Plan>,
    /// lane ai22: m_stateStack.m_timer (zeroed by a push's SIGNAL_0, run by dT by each running stack tick) -- kept
    /// from the target's push on (the script's frames do not read it)
    pub stack_timer: f32,
    /// lane aibody6: func_0057D710's GetScript lookups on this SEAL's body as it stands for the AI's frame (the host's:
    /// its blends' representatives and its anim set) -- the weighted ones' PickVariant `rand()`s are drawn from the game's
    /// stream AT the call ([`Ctl::draw_takes`]), so a [`Effect::TakeWeapon`] carries its draws; `None`: no body (a take's
    /// weighted pick is then refused by the body)
    pub take_plan: Option<TakePlan>,
    /// lane aibody9: CAiSSuspended's words while it is on the stack ([`Ctl::push_suspended`])
    pub suspended: Option<Suspended>,
    /// (lane aibody25) the suspended states under the top one (a film's SetAiEnabled(false) over a doze's), innermost last
    pub suspended_under: Vec<Suspended>,
    /// lane aibody9: the follow's func_005F6350(2) saves while a state covers it (the suspended state's push)
    pub follow_covered: Option<Covered>,
    /// lane aibody9: the entity's node active, m_update_targetlist and m_include_in_targetlist as the suspended state
    /// leaves them (its Tick turns the first two off, its pop gives back what its entry kept); the constructor's true.
    /// SetSleeping's own bits are [`Ctl::entity_on`]
    pub node_active: bool,
    pub update_targetlist: bool,
    pub include_in_targetlist: bool,
}

/// Lane aibody9: CAiSSuspended (ai_states.h; OnSignal OVL2 0x5F1E40, Tick 0x5F1C70) -- what its entry (SIGNAL_0) keeps
/// of the SEAL: the node on (m_nodeActive), its place (m_matrix: BuildMTW of the node, the host's -- `None` not given),
/// the two target-list bits; its flags (SetSnoozing's SetFlags(3, 0)), m_bit0 (SIGNAL_0's SetBit0(true), cleared after
/// each running stack tick) and m_active. m_animset is kept too, but only given back under flag 0x10, which the doze's
/// flags (3) never carry: not kept here.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspended {
    pub flags: u32,
    pub bit0: bool,
    pub active: bool,
    pub node_active: bool,
    pub matrix: Option<[f32; 16]>,
    pub include: bool,
    pub update: bool,
}

/// lane aibody6: func_0057D710's lookups for a weapon kind `w` on a body as it stands -- each blend's representative,
/// top first, GetScript(id, w) else GetScript(id, 0) -- run over a draw source; the draws it took, in order. The pick
/// itself is the body's (`sim::aipose::take_weapon_kind` over [`crate::machine::Draws::any`] of these draws).
#[derive(Clone)]
pub struct TakePlan(pub std::sync::Arc<dyn Fn(i32, &mut dyn FnMut() -> i32) -> Result<Vec<i32>, String> + Send + Sync>);

impl TakePlan {
    /// The lookups of the blends' representatives `reps` (top first) in the anim set `set` of `sets`.
    pub fn of(sets: std::sync::Arc<gamez::animset::AnimSets>, set: usize, reps: Vec<i32>) -> TakePlan {
        TakePlan(std::sync::Arc::new(move |w, rand| {
            let mut taken = vec![];
            for &ty in &reps {
                let mut d = || -> Result<i32, &'static str> {
                    let r = rand();
                    taken.push(r);
                    Ok(r)
                };
                let s = match sets.get_script_drawn(set, ty, w, &mut d)? {
                    Some(s) => Some(s),
                    None => sets.get_script_drawn(set, ty, 0, &mut d)?,
                };
                let _ = s;
            }
            Ok(taken)
        }))
    }
}

impl std::fmt::Debug for TakePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TakePlan")
    }
}

impl PartialEq for TakePlan {
    fn eq(&self, o: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Default for Ctl {
    fn default() -> Self {
        Ctl {
            mode: 1,
            mode_prev: 1,
            m_3f8: 0,
            m_3fc: None,
            asleep: false,
            snoozing: false,
            has_respawned: false,
            debug: false,
            throttles_rest: None,
            stack: None,
            entity_on: true,
            look_mode: None,
            look: None,
            event_look: None,
            group: Some(false),
            params: Default::default(),
            effects: Vec::new(),
            refused: None,
            script: None,
            aware: Default::default(),
            ai_params: None,
            courage: None,
            target_threat: Some(crate::aware::Decay::default()),
            fleeing: false,
            underfire: Default::default(),
            m724: [0.0; 3],
            m730: None,
            animset_moved: false,
            m_768: 1.0,
            speed: 1.0,
            weapon: 0,
            alert_band: 0,
            weapon_kind_kept: None,
            follow_master: None,
            follow_cells: None,
            view: None,
            goal: Default::default(),
            starget: None,
            splan: None,
            spursue: None,
            srush: None,
            rush_covered: None,
            sreload: None,
            sshotat: None,
            savoid: None,
            glance: Default::default(),
            sound: crate::hold::Word::default(),
            tp_covered: None,
            covered_plan: None,
            stack_timer: 0.0,
            take_plan: None,
            suspended: None,
            suspended_under: vec![],
            follow_covered: None,
            node_active: true,
            update_targetlist: true,
            include_in_targetlist: true,
        }
    }
}

impl Ctl {
    /// (lane ai28) One call of CSealCtrl's look (seal_look.cpp) on the carried words, its draws (SetDefaultLookParams'
    /// Rfloats) from the game's stream at the call; `look_mode` kept with the words. Not carried: refused.
    pub fn look_call(&mut self, k: &crate::goal::LookConsts, look: i32, op: &crate::goal::LookOp, rand: &mut dyn FnMut() -> i32) -> Result<bool, String> {
        let l = self.look.as_mut().ok_or("the AI's look (CSealCtrl's m_look_*) not carried")?;
        let mut d = crate::goal::LiveDraws { rand, used: 0 };
        let r = crate::goal::look_call(l, k, look, op, &mut d)?;
        self.look_mode = Some(l.mode as u8);
        Ok(r)
    }

    /// lane aibody6: the takes [`Ctl::weapon_kind`] just asked (func_0058C5D0 -> func_0057D710, inside its caller's
    /// frame) given their GetScript draws from the game's stream `rand` now -- the caller's, right after the call, with
    /// no draw between. A take with no plan is left undrawn (the body refuses its weighted pick); a plan's failure refuses.
    /// (lane ai4) the takes CSealCtrlAi::Tick's band asked, left undrawn for the body's Tick ([`Effect::TickTake`])
    pub fn defer_takes(&mut self) {
        for e in self.effects.iter_mut() {
            if let Effect::TakeWeapon(w, None) = e {
                *e = Effect::TickTake(*w);
            }
        }
    }

    /// (lane n50) [`Effect::TickKind1`] drawn (`r` the game's rand): func_005605A0(2 or 3) -- the weapon to take now
    /// (its [`Effect::TakeWeapon`] handed back, not left), or none (the SEAL already in that kind's anim, or a negative one)
    pub fn kind1_drawn(&mut self, c: &Consts, r: i32) -> Result<Option<i32>, String> {
        let kind = if r as f32 * 4.656_613e-10f32 <= 0.5 { 2 } else { 3 };
        if !self.weapon_kind(c, kind, false)? {
            return Ok(None);
        }
        match self.effects.pop() {
            Some(Effect::TakeWeapon(w, None)) => Ok(Some(w)),
            _ => Err("func_005605A0(kind 1): its take not the last effect".into()),
        }
    }

    pub fn draw_takes(&mut self, rand: &mut dyn FnMut() -> i32) {
        let Some(p) = self.take_plan.clone() else { return };
        let mut err = None;
        for e in self.effects.iter_mut() {
            if let Effect::TakeWeapon(w, d @ None) = e {
                match (p.0)(*w, rand) {
                    Ok(v) => *d = Some(v),
                    Err(x) => {
                        err.get_or_insert(format!("func_0057D710's lookups (weapon kind {w}): {x}"));
                    }
                }
            }
        }
        if let Some(x) = err {
            self.refused.get_or_insert(x);
        }
    }

    /// Lane ai20: CAiState::Signal's own-stack part for `sig`, its goal: ClearGoal(GOAL_NONE) for SIGNAL_0-3 (the
    /// second switch's cases; 4, 5 and 6 drop nothing). Every own-stack signal goes through here with
    /// [`Effect::StackSignal`].
    pub fn own_signal_goal(&mut self, sig: i32) {
        if (0..=3).contains(&sig) {
            crate::goal::clear_goal(&mut self.goal, 0);
        }
    }

    /// Lane ai20: whether the goal's kind is above GOAL_SHOOT (4) -- what AttackTick's SetGoalDir(4) tests. Kinds 5
    /// and 6 are written only by AI_STATE_AVOID's CAiSAvoid (Begin/Tick, GOAL_AVOID), AI_STATE_PATHRECOVER's Tick
    /// (GOAL_RECOVER) and func_00569550 (the vehicle dodge: a HOLD pushed, then GOAL_AVOID) -- with none of those
    /// states (3, 16, 2) on the live stack the carried kind answers (a pop's own-stack SIGNAL_1 clears whatever goal
    /// is set, so a state gone leaves none behind); otherwise refused by name (those states are not live: their
    /// pushes refuse the controller today).
    pub fn goal_above4(&self) -> Result<bool, String> {
        let st = self.stack.as_ref().ok_or("the AI's state stack not computed (a goal of kind 5/6 not excluded)")?;
        if let Some(k) = st.kinds.iter().find(|&&k| k == 2 || k == 3 || k == 16) {
            return Err(format!("state {k} on the stack: its GOAL_AVOID / GOAL_RECOVER (kind 5/6) not carried"));
        }
        Ok(self.goal.kind > 4)
    }

    /// Lane aibody11: func_00572240 (OVL2 0x572240) with an alert entity: the amount (0: data_0064FDD8) added to
    /// m_underfire's value, m_724 the alert's GetTargetPosW (`pos`, the caller's), m_730 its id, ScaleRange(data_0064FDF0)
    /// on m_courage unless it holds the fixed courage, then the group's Abort (GetGroup: an AI in a group -- CAiGroup::Abort
    /// is not written, refused; InGroup not known, refused).
    pub fn take_alert(&mut self, c: &Consts, id: u32, pos: [f32; 3], amount: f32) -> Result<(), String> {
        let (uk, _, _) = c.under.ok_or("func_00572240: the under-fire data not read")?;
        let k = self.courage.as_mut().ok_or("func_00572240's ScaleRange: m_courage not set up (InitAiBrain)")?;
        // `shotat::take` (held to the records' Uf lines by aiattack_record) on the controller's words
        let mut u = crate::shotat::UnderFire { underfire: self.underfire, pos: self.m724, shooter: self.m730, courage: k.value };
        crate::shotat::take(&mut u, &uk, Some((id, pos)), amount);
        self.underfire = u.underfire;
        self.m724 = u.pos;
        self.m730 = u.shooter;
        k.value = u.courage;
        match self.group {
            Some(false) => Ok(()),
            Some(true) => Err("func_00572240: the AI's group's Abort (CAiGroup::Abort) not written".into()),
            None => Err("func_00572240: InGroup not known (GetGroup's Abort)".into()),
        }
    }

    /// (lane aibody15) CSealCtrlAi::Tick's flee test (seal_ai.cpp 7647, offline: data_0045A0C1 is theNetwork's online
    /// byte, 0): not a Navy SEAL, not already fleeing (m_aibit7), not team bit 0x4000000; with the courage parameter
    /// data_0064FE40 the test is the own target held and its word at 0x68C (refused: not carried); else, the courage not
    /// the fixed 42, `data_00650060 * m_courage <= m_targetThreat` with the band at 3 or more; then, the stack not busy
    /// (a flee 15, surrender 6 or hostage 23 on it), m_aibit7 set -- the flee itself (m_3e4, m_3e0 and the states that read
    /// the bit) is refused by name. `held`: TargetHeld (None: not known).
    pub fn flee_test(&mut self, c: &Consts, navy: bool, team: u32, held: Option<bool>) -> Result<(), String> {
        if navy || self.fleeing || team & 0x0400_0000 != 0 {
            return Ok(());
        }
        let (fe40, lim_k, _) = c.flee.ok_or("the flee test's data (data_0064FE40, data_00650060) not read")?;
        let (fixed42, _) = c.courage.ok_or("data_0064FE48 not read")?;
        let p = self.ai_params.ok_or("the flee test: m_aiParams not read")?;
        let range = self.courage.ok_or("the flee test: m_courage not set up (InitAiBrain)")?.value;
        let fixed = fe40 == p.courage;
        let go = if fixed {
            if held.ok_or("the flee test: TargetHeld not known")? {
                return Err("the flee test (the courage data_0064FE40's): the own target's word at 0x68C not carried".into());
            }
            false
        } else if fixed42 != range {
            let lim = lim_k * range;
            if self.aware.band() >= 3 {
                let threat = self.target_threat.ok_or("the flee test: m_targetThreat lost (a SensorTick's goal not computed)")?.value;
                lim <= threat
            } else {
                false
            }
        } else {
            false
        };
        if go {
            let busy = self.stack.as_ref().ok_or("the flee test: the state stack not computed")?.kinds.iter().any(|&k| k == 15 || k == 6 || k == 23);
            if !busy {
                self.fleeing = true;
                return Err("CSealCtrlAi::Tick's flee test set m_aibit7: the flee (m_3e4, m_3e0 and the states reading the bit) not written".into());
            }
        }
        Ok(())
    }

    /// Lane aistate: CSealCtrlAi::Tick's alertness part (after PreTick's StateTick read the band): m_awareTimer's
    /// SetAiAware(m_awarePending, 0, 0) when it runs out, DecayTick(&m_aware, m_aiParams.aware_decay, dT),
    /// Saturate01, and at the Tick's end `m_5c8 += dT`. `who`: SetAiAware's guards (asleep with bit 15, alive).
    pub fn aware_tick(&mut self, c: &Consts, who: crate::aware::Who, navyseal: bool, dt: f32) -> Result<(), String> {
        let Some(p) = self.ai_params else {
            return Err("CSealCtrlAi::Tick: m_aiParams not read (the entry's and type's ai_params)".into());
        };
        // (lane aibody11) after func_00561B90: m_underfire past data_0064FDE8 and SHOTAT not on top -- PushAiState(SHOTAT, 0)
        // (its m_5c m_724, the order sound 13), or, refused, SetAiAware(DIRECTION, m_724) and the words cleared
        let (uk, push_at, _) = c.under.ok_or("CSealCtrlAi::Tick: the under-fire data (data_0064FDD8..) not read")?;
        if !(self.underfire.value <= push_at) && self.stack.as_ref().is_none_or(|st| st.top() != 19) {
            return Err(format!(
                "CSealCtrlAi::Tick: m_underfire {} past data_0064FDE8 ({push_at}): PushAiState(AI_STATE_SHOTAT) on the live controller (sim::shotat's state, its Host) not written",
                self.underfire.value
            ));
        }
        self.aware.tick(who, p.aware_decay, dt, navyseal);
        if let (Some(k), Some((_, rate))) = (self.courage.as_mut(), c.courage) {
            k.tick(rate, dt);
        }
        // (lane aibody15) DecayTick(&m_targetThreat, data_00650028, dT)
        if let (Some(t), Some((_, _, rate))) = (self.target_threat.as_mut(), c.flee) {
            t.tick(rate, dt);
        }
        // (lane aibody11) DecayTick(&m_underfire, data_00650058, dT) -- m_visrange, m_audiofactor, m_dicipline and
        // m_targetThreat's between it and m_courage's are other words
        self.underfire.tick(uk.rate, dt);
        // AlertBand(m_aware) against the alert valve (m_valve[2]: its constructor's 0): a change sets the valve and takes the
        // band's weapon kind -- band 0 func_005604C0 (func_005605A0(m_weapon_kind): the kind kept), band 1
        // func_005604D0(4) (suspicious), bands 2-4 func_005604D0(5) (ready); CSndInstance::AwarenessUpgrade on a rise is
        // the sound's (not played here) -- lane aigoto, after aistate3's refusal
        let band = self.aware.band();
        if band != self.alert_band {
            self.alert_band = band;
            let grouped = self.group.ok_or("CSealCtrlAi::Tick's band weapon: InGroup not known")?;
            if band == 0 {
                let k = self.weapon_kind_kept.ok_or("func_005604C0: m_weapon_kind never written (the allocator's)")?;
                if k == 1 && !grouped {
                    // (lane n50) func_005605A0(kind 1)'s 2-or-3 Rand01 is drawn in the body's Tick with the takes
                    // ([`Effect::TickKind1`], [`Ctl::kind1_drawn`])
                    self.effects.push(Effect::TickKind1);
                } else {
                    self.weapon_kind(c, k, grouped)?;
                }
            } else {
                let a = if band == 1 { 4 } else { 5 };
                // func_00560540: the kind of the body's weapon (the first of data_0066AD00 it is; 2 and 3 read as 1; else 0)
                let kinds = c.kinds.ok_or("func_00560540: data_0066AD00 not read")?;
                let kind = match kinds.iter().position(|&w| w == self.weapon) {
                    Some(2 | 3) => 1,
                    Some(i) => i as u8,
                    None => 0,
                };
                if self.weapon_kind(c, a, grouped)? {
                    self.weapon_kind_kept = Some(kind);
                }
            }
        }
        self.aware.m_5c8 += dt;
        Ok(())
    }

    /// InitAiBrain's part here: m_aiParams as merged, and SetRange6F4(m_aiParams.courage) on the constructor's zero
    /// courage (not the fixed 42: always taken).
    pub fn init_params(&mut self, c: &Consts, p: gamez::chars::AiParams) {
        self.ai_params = Some(p);
        if let Some((fixed, _)) = c.courage {
            let mut k = crate::aware::Decay::default();
            if fixed != k.value {
                k.goal = p.courage;
                k.value = p.courage;
            }
            self.courage = Some(k);
        }
    }

    /// Lane sense4: InitAiBrain's view set-up after the merge (`ai_params` as `init_params` left it): `far` the camera's
    /// reach ([`crate::sense::view_far`]); refused (None left) without the difficulty table.
    pub fn init_view(&mut self, c: &Consts, vc: &crate::sense::ViewConsts, navy: bool, far: f32) {
        let (Some(p), Some(t)) = (self.ai_params, c.difficulty_table) else { return };
        let (q, v) = crate::sense::init_view(vc, &p, navy, &t[c.difficulty as usize], c.difficulty, far);
        self.ai_params = Some(q);
        self.view = Some(v);
    }

    /// GetAiAware and m_5c8 as the script state's Tick reads them.
    pub fn aware_band(&self) -> (i32, f32) {
        (self.aware.band() as i32, self.aware.m_5c8)
    }

    fn refuse(&mut self, why: String) {
        self.refused.get_or_insert(why);
    }

    /// Lane aistate3: func_00570F90 (OVL2): m_768 = t, m_speed = t held between data_00650020 and 1 -- 0.12 (0x3DF5C28F)
    /// when func_005609F0(ai, 1): the body's m_weapon_id is data_0066AD00[2] or [3] (a bored kind). `false`: the
    /// constants not read (the caller refuses).
    pub fn speed_factor(&mut self, c: &Consts, t: f32) -> bool {
        let (Some(k), Some(lo)) = (c.kinds, c.speed_lo) else { return false };
        self.m_768 = t;
        let hi = if self.weapon == k[2] || self.weapon == k[3] { f32::from_bits(0x3DF5_C28F) } else { 1.0 };
        // _saturate(v, lo, hi): above hi to hi, else below lo to lo
        self.speed = if t > hi {
            hi
        } else if t < lo {
            lo
        } else {
            t
        };
        true
    }

    /// Lane aistate3: CSealCtrlAi::PushAiState(state, flags) (seal_aistate.cpp) as far as written: CanPushAiState --
    /// SUSPENDED always; not asleep or dozing without flag 4; the SEAL alive (`alive`); the stack's mask (flag 2 passes it)
    /// and not the top's kind again (flag 1); m_14's held-script bit (flag 8 passes it -- without it refused: m_14 not
    /// kept); CQB always; the stun response refused (its anim's test); the top's own answer
    /// ([`crate::stack::own_can_push`]) -- then CAiStateStack::Push: SIGNAL_2 to the top (written for the script:
    /// func_005F6350(2)'s saves, SetAiBit2(false), the own part [`Effect::StackSignal`]`(2)`, CAiSScript::OnSignal(2) --
    /// m_mode_saved, its anim paused ([`Effect::AnimPause`]), func_00555820(ai, 0) (with m_bit3 func_005558D0: [`Effect::RouteSave`], lane aibody11), m_78
    /// and BindAnimSet(m_530): a no-op unless an ai::SETANIMSET moved the set (refused)); the new state on and SIGNAL_0
    /// to it (CAiState::Signal's Reset / SetActive, the own part: SetAiMode(1) -- 6 with the follow on top --,
    /// func_00570F90(ai, 1.0), SetAiBit2(false), ClearGoal; then its OnSignal(0): written for the follow -- SetAiMode(6),
    /// func_005628F0 and the path's flags (the AI's route: none on this side, every route refuses), the AI-map collision
    /// off, its own words (the follow's tick's)); no script response (the follow's GetScriptResponse is the base's 0);
    /// func_005F7470's words. Returns whether it was pushed; `None` refused (the reason kept).
    pub fn push_state(&mut self, c: &Consts, state: i32, flags: u32, alive: Option<bool>) -> Option<bool> {
        self.push_state_on(c, state, flags, alive, None)
    }

    /// Lane ai27: [`Ctl::push_state`] with func_0054F6E0's answer for SIGNAL_0's SetAiMode(1) (a state that keeps mode
    /// 1: the rush).
    pub fn push_state_on(&mut self, c: &Consts, state: i32, flags: u32, alive: Option<bool>, on_top: Option<bool>) -> Option<bool> {
        use crate::stack;
        if self.refused.is_some() {
            return None;
        }
        let Some(st) = self.stack.clone() else {
            self.refuse(format!("PushAiState({state}): the state stack is not computed"));
            return None;
        };
        if state != stack::SUSPENDED {
            if (self.asleep || self.snoozing) && flags & 4 == 0 {
                return Some(false);
            }
            match alive {
                Some(true) => {}
                Some(false) => return Some(false),
                None => {
                    self.refuse(format!("PushAiState({state}): the SEAL alive not computed"));
                    return None;
                }
            }
            let cur = st.top();
            let mut ok = flags & 2 != 0 || st.c & 1u32.wrapping_shl(state as u32) != 0;
            if ok && flags & 1 == 0 {
                ok = cur != state;
            }
            if ok {
                if flags & 8 == 0 {
                    self.refuse(format!("CanPushAiState({state}, {flags}): m_14's held-script bit (not kept)"));
                    return None;
                }
                if state == stack::STUNRESPONSE {
                    self.refuse("CanPushAiState(STUNRESPONSE): the stun anim's blend test".into());
                    return None;
                }
                if !st.kinds.is_empty() {
                    match stack::own_can_push(cur, state, None) {
                        Ok(r) => ok = r,
                        Err(e) => {
                            self.refuse(format!("CanPushAiState({state}): {e}"));
                            return None;
                        }
                    }
                }
            }
            if !ok {
                return Some(false);
            }
        }
        self.stack_push(c, state, on_top)
    }

    /// Lane ai22: CSealCtrlAi::AttackTick's `PushAiState(AI_STATE_TARGET, 0)` once CanPushAiState allowed it (the
    /// caller's `stack::can_push`), then `m_time = 2.5` and SetActive(true) ([`crate::starget::STarget::begin`]):
    /// [`Ctl::stack_push`] -- SIGNAL_2 to the state covered, the target on, CAiState::Signal(SIGNAL_0)'s own part (the
    /// stack's clock zeroed, SetAiMode(1), func_00570F90(1.0), SetAiBit2(false), ClearGoal) and CAiSTarget::OnSignal(0):
    /// SetAiMode(4). `on_top`: func_0054F6E0 for SetAiMode (the SEAL on top of something), the host's.
    pub fn push_target(&mut self, c: &Consts, on_top: Option<bool>) -> Option<bool> {
        if self.refused.is_some() {
            return None;
        }
        let r = self.stack_push(c, crate::stack::TARGET, on_top);
        if r == Some(true) {
            self.starget = Some(crate::starget::STarget::begin());
            self.stack_timer = 0.0;
        }
        r
    }

    /// Lane ai24: AttackTick's `PushAiState(AI_STATE_PURSUE, 0)` once CanPushAiState allowed it, then m_timer (5 for a
    /// Navy SEAL, else -1), Bit16OnlyT's flags and SetActive(true) ([`crate::pursue::Live::begin`]): [`Ctl::stack_push`]
    /// -- CAiSPursue::OnSignal(0) adds nothing to CAiState::Signal's own part.
    pub fn push_pursue(&mut self, c: &Consts, on_top: Option<bool>, navy: bool, bit16_only: bool) -> Option<bool> {
        if self.refused.is_some() {
            return None;
        }
        let r = self.stack_push(c, crate::stack::PURSUE, on_top);
        if r == Some(true) {
            self.spursue = Some(crate::pursue::Live::begin(navy, bit16_only));
            self.stack_timer = 0.0;
        }
        r
    }

    /// Lane aibody12: AttackTick's `PushAiState(AI_STATE_RELOAD, 0)` once CanPushAiState allowed it (the caller's),
    /// then SetActive(true) ([`crate::sreload::SReload::begin`]): [`Ctl::stack_push`] -- CAiSReload::OnSignal(0) adds
    /// nothing to CAiState::Signal's own part (SetAiMode(1), func_00570F90(1.0), ClearGoal). A target's plan on the
    /// state covered is kept aside ([`Ctl::covered_plan`]).
    pub fn push_reload(&mut self, c: &Consts, on_top: Option<bool>) -> Option<bool> {
        if self.refused.is_some() {
            return None;
        }
        if self.covered_plan.is_some() {
            self.refuse("PushAiState(RELOAD): a plan already kept under a covering state".into());
            return None;
        }
        let r = self.stack_push(c, crate::stack::RELOAD, on_top);
        if r == Some(true) {
            self.covered_plan = self.splan.take();
            self.sreload = Some(crate::sreload::SReload::begin());
            self.stack_timer = 0.0;
        }
        r
    }

    /// CAiStateStack::Push (seal_aistate.cpp) of a state CanPushAiState allowed: SIGNAL_2 to the state covered (written
    /// for the script), the new state on and SIGNAL_0 to it -- written for the follow and the target (lane ai22).
    pub fn stack_push(&mut self, c: &Consts, state: i32, on_top: Option<bool>) -> Option<bool> {
        use crate::stack;
        let Some(st) = self.stack.clone() else {
            self.refuse(format!("PushAiState({state}): the state stack is not computed"));
            return None;
        };
        // CAiStateStack::Push: SIGNAL_2 to the state covered
        match st.kinds.first().copied() {
            None => {}
            Some(stack::SCRIPT) => {
                let Some(k) = self.script.as_ref() else {
                    self.refuse("CAiSScript::OnSignal(2): the script's words not kept".into());
                    return None;
                };
                let bit3 = k.bit3;
                if self.animset_moved {
                    self.effects.push(Effect::ScriptSetAside);
                }
                let anim = k.anim;
                // lane aigoto2: func_005F6350(2)'s saves (the stance and bit 2 the caller's, from the host) and the
                // script's m_mode_saved
                let cov = Covered { stance: None, bit2: None, mode: self.mode, speed: self.speed };
                if let Some(k) = self.script.as_mut() {
                    k.covered = Some(cov);
                    k.mode_saved = Some(self.mode);
                }
                self.effects.push(Effect::StackSignal(2));
                // (lane ai20) CAiState::Signal's own part: SIGNAL_2 clears the goal
                self.own_signal_goal(2);
                if let Some(a) = anim {
                    self.effects.push(Effect::AnimPause(a));
                }
                self.effects.push(if bit3 { Effect::RouteSave } else { Effect::RouteClear(false) });
            }
            Some(stack::RUSH) => {
                // (lane ai27) func_005F6350(2)'s saves (the stance and bit 2 the caller's), the own part; CAiSRush::
                // OnSignal(2) does nothing
                self.rush_covered = Some(Covered { stance: None, bit2: None, mode: self.mode, speed: self.speed });
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
            }
            // (lane aibody12) the target or the pursuit covered by the reload: func_005F6350(2)'s saves (the stance and
            // bit 2 the caller's), the own part; CAiSTarget::OnSignal(2) and CAiSPursue::OnSignal(2) do nothing
            // (lane n50) -- whatever is pushed (both OnSignal(2)s are empty): corpseC 1508's SHOTAT over Road1's PURSUE
            // (the record's `P + 19 .. s 19 12 1`) refused here. Control `N50_NO_SHOTAT_OVER_TP=1`: the reload's alone
            Some(stack::TARGET) | Some(stack::PURSUE)
                if state == stack::RELOAD || std::env::var("N50_NO_SHOTAT_OVER_TP").map_or(true, |v| v != "1") =>
            {
                self.tp_covered = Some(Covered { stance: None, bit2: None, mode: self.mode, speed: self.speed });
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
            }
            // (lane aibody16) the follow covered by the shot-at push (Road4 behind Road3): func_005F6350(2)'s saves (the
            // stance and bit 2 the caller's, from the host), the own part, CAiSFollow::OnSignal(2) (seal_aifollow.cpp):
            // SetAiMode(1) -- AiStateIs(FOLLOW) still: 6 --, the host's path flag, SetDoAiMapCollide(true) and SetAiBit2's
            // part ([`Effect::FollowSignal`]`(2)`, the caller's to apply at once); its m_master = 0 makes the next
            // CheckMaster's UpdatePhase(0), which OnSignal(3)'s own UpdatePhase(0) has done before it
            // (lane aibody19) CAiSFollow::OnSignal(2) reads nothing of the state pushed (seal_aifollow.cpp): any push
            // covers the follow so (a state whose own SIGNAL_0 is not written still refuses below)
            Some(stack::FOLLOW) => {
                self.follow_covered = Some(Covered { stance: None, bit2: None, mode: self.mode, speed: self.speed });
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
                self.set_ai_mode(c, 1, on_top);
                self.effects.push(Effect::FollowSignal(2));
            }
            Some(t) => {
                self.refuse(format!("CAiStateStack::Push: SIGNAL_2 to state {t} (its OnSignal not written)"));
                return None;
            }
        }
        // (lane aibody14) SHOTAT's OnSignal(0) is the caller's (`sim::shotat::ShotAt::begin` on its host, mzfree's push)
        // (lane n47) AVOID's OnSignal(0) -- a prone SEAL stood to a crouch -- is the caller's, and its Begin (mzfree's push)
        if state != stack::FOLLOW && state != stack::TARGET && state != stack::PURSUE && state != stack::RUSH && state != stack::RELOAD && state != stack::SHOTAT && state != stack::AVOID {
            self.refuse(format!("CAiStateStack::Push: state {state}'s SIGNAL_0 (its OnSignal and Tick not written)"));
            return None;
        }
        let mut s2 = st;
        s2.kinds.insert(0, state);
        self.stack = Some(s2);
        // SIGNAL_0's own part, then the state's OnSignal(0)
        self.effects.push(Effect::StackSignal(0));
        // (lane ai20) CAiState::Signal's own part: SIGNAL_0 clears the goal
        self.own_signal_goal(0);
        self.set_ai_mode(c, 1, on_top);
        if !self.speed_factor(c, 1.0) {
            self.refuse("func_00570F90: data_0066AD00 / data_00650020 not read".into());
            return None;
        }
        if state == stack::TARGET {
            // CAiSTarget::OnSignal(0)
            self.set_ai_mode(c, 4, on_top);
        } else if state == stack::PURSUE {
            // (lane ai24) CAiSPursue::OnSignal(0): nothing
        } else if state == stack::RUSH {
            // (lane ai27) CAiSRush::OnSignal(0): its SetStance(STAND) and draws are the caller's (`rush::Rush::begin`)
        } else if state == stack::RELOAD {
            // (lane aibody12) CAiSReload::OnSignal: empty
        } else if state == stack::SHOTAT {
            // (lane aibody14) CAiSShotAt::OnSignal(0): the caller's (`shotat::ShotAt::begin`: the stance, the wait, the order anim)
        } else if state == stack::AVOID {
            // (lane n47) CAiSAvoid::OnSignal(0): SetStance(CROUCH) for a prone SEAL, the caller's
        } else {
            self.set_ai_mode(c, 6, None);
            self.effects.push(Effect::RouteEnd);
        }
        if let Some(st) = self.stack.as_mut() {
            st.update(false);
        }
        if self.refused.is_some() { None } else { Some(true) }
    }

    /// Lane aibody9: CSealCtrlAi::SetSnoozing(true)'s push (seal_ai.cpp 0x56D6A0): PushAiState(AI_STATE_SUSPENDED, 1) --
    /// CanPushAiState passes the suspension always -- then CAiStateStack::Push (seal_aistate.cpp): SIGNAL_2 to the state on top
    /// (the script: as [`Ctl::stack_push`]'s, its func_005F6350(2) saves now with the host's stance words `bits`; the
    /// follow: func_005F6350(2)'s saves ([`Ctl::follow_covered`]), SetAiBit2(false), the own part, CAiSFollow::OnSignal(2)
    /// -- the path's m_20 bit 0 off, the collision on, SetAiMode(1) (6: the follow is still on top) and m_master 0, the
    /// host's ([`Effect::FollowSignal`]`(2)`)); the suspended state on and SIGNAL_0 to it -- CAiState::Signal's Reset
    /// (m_bit0 set, active), the own part (SetAiMode(1) with the top test `on_top`, func_00570F90(1.0), SetAiBit2(false),
    /// ClearGoal), CAiSSuspended::OnSignal(0): StopThrottles(false) ([`Effect::StopThrottles`]), the node's m_active, its
    /// world matrix (`mtw`, the host's), the target-list bits kept; no script response (the base's 0); func_005F7470's
    /// words; then SetSnoozing's SetFlags(3, 0) and m_active. `None` refused.
    /// Lane aibody25: CSealCtrlAi::PreTick's suspended arm (seal_ai.cpp 0x56DE10) returns early -- StateTick, the slices
    /// widened (ai_slice0/1/4: not carried, their readers refuse), m_1060_bit11 (no ground probe), the answer
    /// `!aiEnabled && data_0064FF90 (1) && the node's m_active` (the suspended state's first Tick turned the node off:
    /// false) -- for an AI under AI_STATE_SUSPENDED that is awake or while the AI is switched off (a film's
    /// SetAiEnabled(false)): no EventTick, no sensing, no states' frame, the body held as a dozing one's.
    pub fn pretick_held(&self, ai_enabled: bool) -> bool {
        self.refused.is_none() && self.stack.as_ref().is_some_and(|s| s.is(crate::stack::SUSPENDED)) && (!(self.asleep || self.snoozing) || !ai_enabled)
    }

    pub fn push_suspended(&mut self, c: &Consts, on_top: Option<bool>, bits: Option<(i32, Option<bool>)>, mtw: Option<[f32; 16]>) -> Option<bool> {
        use crate::stack;
        if self.refused.is_some() {
            return None;
        }
        let Some(st) = self.stack.clone() else {
            self.refuse("PushAiState(18): the state stack is not computed".into());
            return None;
        };
        let (stance, bit2) = match bits {
            Some((s, b)) => (Some(s), b),
            None => (None, None),
        };
        match st.kinds.first().copied() {
            None => {}
            Some(stack::SCRIPT) => {
                let Some(k) = self.script.as_ref() else {
                    self.refuse("CAiSScript::OnSignal(2): the script's words not kept".into());
                    return None;
                };
                let bit3 = k.bit3;
                if self.animset_moved {
                    self.effects.push(Effect::ScriptSetAside);
                }
                let anim = k.anim;
                let cov = Covered { stance, bit2, mode: self.mode, speed: self.speed };
                if let Some(k) = self.script.as_mut() {
                    k.covered = Some(cov);
                    k.mode_saved = Some(self.mode);
                }
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
                if let Some(a) = anim {
                    self.effects.push(Effect::AnimPause(a));
                }
                self.effects.push(if bit3 { Effect::RouteSave } else { Effect::RouteClear(false) });
            }
            Some(stack::FOLLOW) => {
                self.follow_covered = Some(Covered { stance, bit2, mode: self.mode, speed: self.speed });
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
                // CAiSFollow::OnSignal(2): SetAiMode(1) -- AiStateIs(AI_STATE_FOLLOW) still: 6
                self.set_ai_mode(c, 1, on_top);
                self.effects.push(Effect::FollowSignal(2));
            }
            // (lane aibody25) a suspended state covered: its OnSignal(2) does nothing; CAiState::Signal's own part
            Some(stack::SUSPENDED) => {
                let Some(under) = self.suspended.take() else {
                    self.refuse("CAiSSuspended::OnSignal(2): the covered suspended state's words not kept".into());
                    return None;
                };
                self.suspended_under.push(under);
                self.effects.push(Effect::StackSignal(2));
                self.own_signal_goal(2);
            }
            Some(t) => {
                self.refuse(format!("CAiStateStack::Push(18): SIGNAL_2 to state {t} (its OnSignal not written)"));
                return None;
            }
        }
        let mut s2 = st;
        s2.kinds.insert(0, stack::SUSPENDED);
        self.stack = Some(s2);
        self.stack_timer = 0.0;
        self.effects.push(Effect::StackSignal(0));
        self.own_signal_goal(0);
        self.set_ai_mode(c, 1, on_top);
        if !self.speed_factor(c, 1.0) {
            self.refuse("func_00570F90: data_0066AD00 / data_00650020 not read".into());
            return None;
        }
        // CAiSSuspended::OnSignal(0)
        self.effects.push(Effect::StopThrottles);
        self.suspended = Some(Suspended {
            flags: 3,
            bit0: true,
            active: true,
            node_active: self.node_active && self.entity_on,
            matrix: mtw,
            include: self.include_in_targetlist,
            update: self.update_targetlist,
        });
        if let Some(st) = self.stack.as_mut() {
            st.update(false);
        }
        if self.refused.is_some() { None } else { Some(true) }
    }

    /// Lane aibody9: CAiStateStack::Tick (OVL2 0x5F8030) with the suspended state on top, as CSealCtrlAi::PreTick runs
    /// StateTick for it (seal_ai.cpp 0x56DE10: before the doze's early return): its own stack empty, so CAiSSuspended::Tick
    /// (0x5F1C70) -- no fade (flag 8: not the doze's), and on m_bit0 (its first frame) the node off (flag 1), the target
    /// list no longer updated (flag 2), out of the lists (flag 4: not the doze's) -- Result() running while m_active; then
    /// func_005F7470's words, SetFlags(0, 0x80000000), the stack's clock and m_bit0 cleared.
    pub fn suspended_tick(&mut self, dt: f32) {
        if self.refused.is_some() {
            return;
        }
        let Some(mut s) = self.suspended.clone() else {
            return self.refuse("CAiSSuspended::Tick: its words not kept".into());
        };
        if !s.active {
            return self.refuse("CAiSSuspended::Tick: inactive (the stack's pop of it) not written".into());
        }
        if s.flags & 8 != 0 {
            return self.refuse("CAiSSuspended::Tick: the fade (flag 8) not written".into());
        }
        if s.bit0 {
            if s.flags & 1 != 0 {
                self.node_active = false;
            }
            if s.flags & 2 != 0 {
                self.update_targetlist = false;
            }
            if s.flags & 4 != 0 {
                self.include_in_targetlist = false;
            }
        }
        s.bit0 = false;
        self.suspended = Some(s);
        self.stack_timer += dt;
        if let Some(st) = self.stack.as_mut() {
            st.update(false);
        }
    }

    /// Lane aibody9: CSealCtrlAi::SetSnoozing(false)'s PopAiState(AI_STATE_SUSPENDED) (CAiStateStack::Pop(ai, 18): only
    /// with it on top) -- CAiState::Signal(SIGNAL_1): func_005F6350(1) (SetDebug(false)), its own stack PopAll'd (empty),
    /// func_005F6190 (m_54 -1), the own part (StackSignal(1), ClearGoal, SetAiBit2(false)); CAiSSuspended::OnSignal(1):
    /// the node back in the world (a SEAL's node is the world's child: nothing reparents it in the free mission),
    /// TeleportTo(&m_matrix) ([`Effect::Teleport`]), the node's m_active and the two list bits given back (no anim set:
    /// flag 0x10 not the doze's); data_0044D630/628 (18: SIGNAL_3's kind-24 test false); SIGNAL_3 to the state under
    /// it -- the follow: func_005F6350(3) from [`Ctl::follow_covered`] (StanceRestore, SetAiMode, func_00570F90), the own
    /// part (StackSignal(3), ClearGoal), CAiSFollow::OnSignal(3) (SetAiMode(6), the host's path flag, step and collision:
    /// [`Effect::FollowSignal`]`(3)`); the script: as [`pop_top`]'s; func_005F7470's words. `None` refused.
    pub fn pop_suspended(&mut self, c: &Consts, on_top: Option<bool>) -> Option<()> {
        use crate::stack;
        if self.refused.is_some() {
            return None;
        }
        if !self.stack.as_ref().is_some_and(|s| s.is(stack::SUSPENDED)) {
            // PopAiState(18) with another state on top: nothing
            return Some(());
        }
        let Some(s) = self.suspended.take() else {
            self.refuse("CAiSSuspended::OnSignal(1): its words not kept".into());
            return None;
        };
        self.debug = false;
        self.effects.push(Effect::StackSignal(1));
        self.own_signal_goal(1);
        let Some(m) = s.matrix else {
            self.refuse("CAiSSuspended::OnSignal(1): TeleportTo(m_matrix) -- the node's world matrix at the push not given".into());
            return None;
        };
        self.effects.push(Effect::Teleport(m));
        // (lane aibody25) with flags 0x10 (SetAiEnabled's) OnSignal(1) binds the set SIGNAL_0 saved (m_animset at the
        // push: after the covered script's own bind of m_530) -- the set the held body still has (a held body runs no
        // script, binds nothing): BindAnimSet's same-set no-op, not written as a call
        self.node_active = s.node_active;
        self.update_targetlist = s.update;
        self.include_in_targetlist = s.include;
        if let Some(st) = self.stack.as_mut() {
            st.kinds.remove(0);
        }
        match self.stack.as_ref().and_then(|s| s.kinds.first().copied()) {
            None => {}
            Some(stack::FOLLOW) => {
                let Some(cov) = self.follow_covered.take() else {
                    self.refuse("func_005F6350(3): the follow's saves not kept".into());
                    return None;
                };
                let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                    self.refuse("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    return None;
                };
                self.effects.push(Effect::StanceRestore(stance, bit2));
                self.set_ai_mode(c, cov.mode, on_top);
                if !self.speed_factor(c, cov.speed) {
                    self.refuse("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    return None;
                }
                self.effects.push(Effect::StackSignal(3));
                self.own_signal_goal(3);
                self.set_ai_mode(c, 6, on_top);
                self.effects.push(Effect::FollowSignal(3));
            }
            Some(stack::SCRIPT) => {
                let cov = {
                    let Some(k) = self.script.as_ref() else {
                        self.refuse("CAiStateStack::Pop: the script's words not kept".into());
                        return None;
                    };
                    if k.f.flags & 4 != 0 {
                        self.refuse("CAiSScript::OnSignal(3): the held sequence (m_flags bit 2: its stop and resume) not written".into());
                        return None;
                    }
                    if self.animset_moved {
                        self.effects.push(Effect::ScriptSetBack);
                    }
                    k.covered
                };
                let Some(cov) = cov else {
                    self.refuse("func_005F6350(3): the covered state's saves not kept".into());
                    return None;
                };
                let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                    self.refuse("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    return None;
                };
                self.effects.push(Effect::StanceRestore(stance, bit2));
                self.set_ai_mode(c, cov.mode, on_top);
                if !self.speed_factor(c, cov.speed) {
                    self.refuse("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    return None;
                }
                self.effects.push(Effect::StackSignal(3));
                self.own_signal_goal(3);
                let k = self.script.as_mut().unwrap();
                let bit3 = k.bit3;
                let Some(saved) = k.mode_saved.take() else {
                    self.refuse("CAiSScript::OnSignal(3): m_mode_saved not kept".into());
                    return None;
                };
                k.covered = None;
                let anim = k.anim;
                if anim.is_some() {
                    k.f.w.held_once = true;
                    k.f.w.m60 = 0.0;
                }
                self.set_ai_mode(c, saved, on_top);
                if let Some(a) = anim {
                    self.effects.push(Effect::AnimResume(a));
                }
                self.effects.push(if bit3 { Effect::RouteGiveBack } else { Effect::RouteClear(false) });
            }
            // (lane aibody25) a suspended state under it: CAiSSuspended::OnSignal(3)'s SetBit0(true) (its next Tick runs its
            // first-frame part again), CAiState::Signal's own part
            Some(stack::SUSPENDED) => {
                let Some(mut under) = self.suspended_under.pop() else {
                    self.refuse("CAiSSuspended::OnSignal(3): the covered suspended state's words not kept".into());
                    return None;
                };
                under.bit0 = true;
                self.suspended = Some(under);
                self.effects.push(Effect::StackSignal(3));
                self.own_signal_goal(3);
            }
            Some(t) => {
                self.refuse(format!("CAiStateStack::Pop of the suspended state: SIGNAL_3 to state {t} (its OnSignal(3) not written)"));
                return None;
            }
        }
        if let Some(st) = self.stack.as_mut() {
            st.update(false);
        }
        if self.refused.is_some() { None } else { Some(()) }
    }

    /// Lane aistate3: func_005605A0(ai, kind) (OVL2, seal_ai.cpp's port spelling) for a kind other than 1 (kind 1's draw
    /// is the caller's: `rand() * 4.656613e-10 <= 0.5` gives 2, else 3, through the same call) -- none in a group but
    /// kind 6 (`grouped`: InGroup); else w = data_0066AD00[kind] and, when the body's m_weapon_id is not w,
    /// func_0058C5D0(seal, w) -- w taken unless negative ([`Effect::TakeWeapon`]) -- and func_00570F90(ai, m_768).
    /// Returns whether the kind was taken; `Err` the constants not read.
    pub fn weapon_kind(&mut self, c: &Consts, kind: u8, grouped: bool) -> Result<bool, String> {
        if grouped && kind != 6 {
            return Ok(false);
        }
        let k = c.kinds.ok_or("func_005605A0: data_0066AD00 (the kinds' anim kinds) not read")?;
        let w = *k.get(kind as usize).ok_or("func_005605A0: a kind past the table")?;
        if w == self.weapon {
            return Ok(false);
        }
        let taken = w >= 0;
        if taken {
            self.weapon = w;
            self.effects.push(Effect::TakeWeapon(w, None));
        }
        if !self.speed_factor(c, self.m_768) {
            return Err("func_00570F90: data_00650020 (the speed's floor) not read".into());
        }
        Ok(taken)
    }

    /// Lane ai6: the state stack a mission's AI SEAL has before its first frame (held by `tests/ai_created.rs` on
    /// four records, every AI SEAL of m51): the creation's PopAll (`P * -1`: empty, m_c -1, m_10 0) and then one
    /// push -- a Navy SEAL's FOLLOW (9: CSealUnit::Tick's m_a1 chain, IssueCommand(4)'s ClearAiState and
    /// PushAiState(AI_STATE_FOLLOW, 0), seal_unit.cpp / seal_command.cpp) or anyone else's SCRIPT (1: ActivateEx's
    /// PushAiState(AI_STATE_SCRIPT, 1) on the task's anim activated). The words func_005F7470 leaves
    /// ([`crate::stack::Stack::update`], no group with cameras). Which push a SEAL gets is the caller's
    /// (`navy`: IsNavySeal) -- the two callers themselves are not run here.
    pub fn created_stack(navy: bool) -> crate::stack::Stack {
        let mut st = crate::stack::Stack {
            kinds: vec![if navy { crate::stack::FOLLOW } else { crate::stack::SCRIPT }],
            ..Default::default()
        };
        st.update(false);
        st
    }

    /// Lane ai7: OnMissionStart's ActivateEx(1, true) on the creation's empty stack: PushAiState(AI_STATE_SCRIPT, 1)
    /// -- [`Ctl::created_stack`]`(false)` -- and the script's words as the push and ActivateEx leave them:
    /// CAiState::Signal(0)'s Reset and OnSignal(4) (the response name, the hold, m_mode / m_seq / m_5f 255, held
    /// once, m_60 0, m_58 0, the kept set 0, bit 3 off), SetActive(true); its own OnSignal(0) (the same words); then
    /// ActivateEx's m_58 = the anim, m_active. Signal(0)'s own-stack part (SetAiMode(1), the speed, ClearGoal) is
    /// the creation's (held by `tests/ai_created.rs`).
    pub fn push_script(&mut self, anim: Option<usize>) {
        self.stack = Some(Ctl::created_stack(false));
        let mut f = crate::script::Full::default();
        crate::script::apply(&mut f, &crate::script::Op::Signal { sig: 4, anim: false });
        crate::script::apply(&mut f, &crate::script::Op::Signal { sig: 0, anim: false });
        self.script = Some(Script { f, anim, active: true, bit3: false, animset: false, mode_saved: None, covered: None });
    }

    /// Lane ai7: CAiSScript::Tick (OVL2 0x5F37C0) on the script on top of the stack: [`crate::script::tick`] on its
    /// words (held to socom-port lane S19's SS lines by `tests/script_record.rs`) and the anim's sequence calls it
    /// makes ([`Effect::Seq`]). Its result: `Some(false)` done (SetActive(false): no anim, or it stopped) -- Result()
    /// is then AI_DONE and CAiStateStack::Tick pops the script at once ([`Ctl::pop_script`]); `Some(true)` running;
    /// `None` refused.
    pub fn script_tick(&mut self, c: &Consts, i: &ScriptIn) -> Option<bool> {
        if self.refused.is_some() {
            return None;
        }
        if !self.stack.as_ref().is_some_and(|s| s.kinds.first() == Some(&crate::stack::SCRIPT)) {
            self.refuse("CAiSScript::Tick: the script is not the stack's top (its state's words not kept)".into());
            return None;
        }
        let Some(mut k) = self.script.clone() else {
            self.refuse("CAiSScript::Tick: the script's words not kept".into());
            return None;
        };
        let Some(waits) = c.script_waits else {
            self.refuse("CAiSScript::Tick: data_00650B80 (the bands' waits) not read".into());
            return None;
        };
        let Some(anim) = k.anim else {
            k.active = false;
            self.script = Some(k);
            self.pop_script();
            return Some(false);
        };
        let Some(running) = i.running else {
            self.refuse("CAiSScript::Tick: CZAnim::Running of the script's anim not known".into());
            return None;
        };
        if !running {
            k.active = false;
            self.script = Some(k);
            self.pop_script();
            return Some(false);
        }
        if k.f.named {
            self.refuse("CAiSScript::Tick: a response sequence (its name not kept)".into());
            return None;
        }
        // past ResponseDone (no response): held once, or the band
        let (aware, t5c8) = if k.f.w.held_once {
            (0, 0.0)
        } else {
            match i.aware {
                Some(a) => a,
                None => {
                    self.refuse(
                        "CAiSScript::Tick: GetAiAware / m_5c8 -- the AI's alertness not known (its run-down is ours, \
                         `Ctl::aware_tick`; an input was not)"
                            .into(),
                    );
                    return None;
                }
            }
        };
        let before = k.f.w;
        let exists = (i.exists)(aiseq(aware));
        let inp = crate::script::In {
            anim: true,
            running: 1,
            has_resp: false,
            resp_running: 0,
            dt: i.dt,
            aware,
            t5c8,
            exists: exists as i32,
        };
        let b = crate::script::tick(&mut k.f.w, &inp, &waits, Default::default());
        if b == crate::script::Branch::Changed {
            let (mode, cur, next) = (before.mode, aiseq(before.mode), aiseq(aware));
            if mode == 0 && aware == 1 {
                // m_animset = seal->m_animset: the body's set (kept for the fall back)
                self.refuse("CAiSScript::Tick: a rise 0 -> 1 keeps the SEAL's anim set (the body's)".into());
                k.animset = true;
                self.effects.push(Effect::Seq { anim, op: SeqOp::Pause, name: cur.into() });
            } else if aware == 0 && mode == 1 {
                self.effects.push(Effect::Seq { anim, op: SeqOp::Resume, name: next.into() });
                if k.animset {
                    self.refuse("CAiSScript::Tick: the kept anim set bound back (BindAnimSet)".into());
                    k.animset = false;
                }
            } else {
                self.effects.push(Effect::Seq { anim, op: SeqOp::Stop, name: cur.into() });
                self.effects.push(Effect::Seq { anim, op: SeqOp::Activate, name: next.into() });
                k.bit3 = false;
                self.effects.push(Effect::RouteClear(false));
            }
        }
        self.script = Some(k);
        Some(true)
    }

    /// Lane ai22: CAiStateStack::Pop of the target state (its Tick answered done): CAiState::Signal(SIGNAL_1) --
    /// func_005F6350(1)'s SetDebug(false), its own stack PopAll'd (the caller's: the plan's leave), func_005F6190 (m_54
    /// Reset's -1: nothing), the own-stack part ([`Effect::StackSignal`]`(1)`, ClearGoal, SetAiBit2(false)) --,
    /// CAiSTarget::OnSignal(1) (nothing); data_0044D630 = 26; then SIGNAL_3 to the state under it.
    /// Lane ai23: the script under it, as [`pop_top`]'s follow: func_005F6350(3) from SIGNAL_2's saves ([`Covered`]: the
    /// stance and bit 2 handed back for the caller's SetStanceDelayed(stance, -1) / SetAiBit2, then SetAiMode(mode) and
    /// func_00570F90(speed)), the own part (StackSignal(3), ClearGoal), CAiSScript::OnSignal(3): SetAiMode(m_mode_saved),
    /// its anim resumed (m_held_once, m_60 0, [`Effect::AnimResume`]), the route's clear; data_0044D630 26 so the
    /// kind-24 test is off. Refused: the held sequence (flag bit 2), m_bit3's route, a moved anim set, saves not kept.
    /// `top`: func_0054F6E0 for the SetAiMode calls. Err once refused (the refusal kept).
    /// (lane n50) CAiStateStack::Tick over a follow its master's death left inactive (CZSealBody::OnDeath's
    /// SetFollowMaster(0): `m_active` 0) -- AI_DONE without its Tick, then Pop: SIGNAL_1 to the follow (its own part,
    /// CAiSFollow::OnSignal(1), the caller's), the state gone. A state left under it would take SIGNAL_3: refused (the
    /// records' followers hold the follow alone, `P - 9 .. n 0`).
    pub fn pop_follow_inactive(&mut self) -> Result<(), String> {
        if !self.stack.as_ref().is_some_and(|s| s.kinds.first() == Some(&crate::stack::FOLLOW)) {
            self.refuse("CAiStateStack::Pop: the follow not on top".into());
            return Err(self.refused.clone().unwrap_or_default());
        }
        self.debug = false;
        self.effects.push(Effect::StackSignal(1));
        self.own_signal_goal(1);
        let st = self.stack.as_mut().unwrap();
        st.kinds.remove(0);
        if !st.kinds.is_empty() {
            self.refuse("CAiStateStack::Pop: a state under the dead master's follow (its SIGNAL_3) not written".into());
            return Err(self.refused.clone().unwrap_or_default());
        }
        st.update(false);
        Ok(())
    }

    pub fn pop_target(&mut self, c: &Consts, top: Option<bool>) -> Result<Option<(i32, bool)>, String> {
        // (lane ai24) the pursuit's pop is the same: CAiSPursue::OnSignal(1) does nothing
        // (lane ai27) the rush's too: its OnSignal(1) (the count, func_005628F0) is the caller's, before
        // (lane aibody12) the reload's too: CAiSReload::OnSignal(1) is empty (its plan's leave the caller's)
        // (lane aibody15) the shot-at state's: its OnSignal(1) (`ShotAt::end`) the caller's, before
        // (lane n47) the avoidance's too: its OnSignal(1) (ClearGoal(GOAL_AVOID), m_stamp.Reset()) the caller's, before
        if !self.stack.as_ref().is_some_and(|s| matches!(s.kinds.first(), Some(&crate::stack::TARGET) | Some(&crate::stack::PURSUE) | Some(&crate::stack::RUSH) | Some(&crate::stack::RELOAD) | Some(&crate::stack::SHOTAT) | Some(&crate::stack::AVOID))) {
            self.refuse("CAiStateStack::Pop: the target / pursuit state not on top".into());
            return Err(self.refused.clone().unwrap_or_default());
        }
        self.debug = false;
        self.effects.push(Effect::StackSignal(1));
        self.own_signal_goal(1);
        if let Some(st) = self.stack.as_mut() {
            st.kinds.remove(0);
        }
        match self.stack.as_ref().and_then(|s| s.kinds.first().copied()) {
            None => {
                if let Some(st) = self.stack.as_mut() {
                    st.update(false);
                }
                Ok(None)
            }
            Some(crate::stack::SCRIPT) => {
                let r = (|| -> Result<(i32, bool), String> {
                    let k = self.script.as_ref().ok_or("CAiStateStack::Pop: the script's words not kept")?;
                    if k.f.flags & 4 != 0 {
                        return Err("CAiSScript::OnSignal(3): the held sequence (m_flags bit 2: its stop and resume) not written".into());
                    }
                    if self.animset_moved {
                        self.effects.push(Effect::ScriptSetBack);
                    }
                    let cov = k.covered.ok_or("func_005F6350(3): the covered state's saves not kept")?;
                    let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                        return Err("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    };
                    self.set_ai_mode(c, cov.mode, top);
                    if !self.speed_factor(c, cov.speed) {
                        return Err("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    }
                    self.effects.push(Effect::StackSignal(3));
                    self.own_signal_goal(3);
                    let k = self.script.as_mut().unwrap();
                    let bit3 = k.bit3;
                    let saved = k.mode_saved.take().ok_or("CAiSScript::OnSignal(3): m_mode_saved not kept")?;
                    k.covered = None;
                    let anim = k.anim;
                    if anim.is_some() {
                        k.f.w.held_once = true;
                        k.f.w.m60 = 0.0;
                    }
                    self.set_ai_mode(c, saved, top);
                    if let Some(a) = anim {
                        self.effects.push(Effect::AnimResume(a));
                    }
                    self.effects.push(if bit3 { Effect::RouteGiveBack } else { Effect::RouteClear(false) });
                    if let Some(st) = self.stack.as_mut() {
                        st.update(false);
                    }
                    Ok((stance, bit2))
                })();
                match r {
                    Ok(x) => match &self.refused {
                        Some(e) => Err(e.clone()),
                        None => Ok(Some(x)),
                    },
                    Err(e) => {
                        self.refuse(e.clone());
                        Err(e)
                    }
                }
            }
            Some(crate::stack::RUSH) => {
                // (lane ai27) func_005F6350(3) from SIGNAL_2's saves, the own part, CAiSRush::OnSignal(3): SetActive(false)
                let r = (|| -> Result<(i32, bool), String> {
                    let cov = self.rush_covered.take().ok_or("func_005F6350(3): the rush's saves not kept")?;
                    let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                        return Err("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    };
                    self.set_ai_mode(c, cov.mode, top);
                    if !self.speed_factor(c, cov.speed) {
                        return Err("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    }
                    self.effects.push(Effect::StackSignal(3));
                    self.own_signal_goal(3);
                    self.srush.as_mut().ok_or("CAiSRush::OnSignal(3): the rush's words not kept")?.on_uncover();
                    if let Some(st) = self.stack.as_mut() {
                        st.update(false);
                    }
                    Ok((stance, bit2))
                })();
                match r {
                    Ok(x) => match &self.refused {
                        Some(e) => Err(e.clone()),
                        None => Ok(Some(x)),
                    },
                    Err(e) => {
                        self.refuse(e.clone());
                        Err(e)
                    }
                }
            }
            // (lane aibody12) the target or the pursuit the reload covered: func_005F6350(3) from SIGNAL_2's saves, the
            // own part; CAiSTarget::OnSignal(3) ClearGoal(GOAL_NONE), CAiSPursue::OnSignal(3) nothing; the target's
            // own plan back on its stack
            Some(t @ (crate::stack::TARGET | crate::stack::PURSUE)) if self.tp_covered.is_some() => {
                let r = (|| -> Result<(i32, bool), String> {
                    let cov = self.tp_covered.take().ok_or("func_005F6350(3): the covered state's saves not kept")?;
                    let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                        return Err("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    };
                    self.set_ai_mode(c, cov.mode, top);
                    if !self.speed_factor(c, cov.speed) {
                        return Err("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    }
                    self.effects.push(Effect::StackSignal(3));
                    self.own_signal_goal(3);
                    if t == crate::stack::TARGET {
                        crate::goal::clear_goal(&mut self.goal, 0);
                    }
                    self.splan = self.covered_plan.take();
                    if let Some(st) = self.stack.as_mut() {
                        st.update(false);
                    }
                    Ok((stance, bit2))
                })();
                match r {
                    Ok(x) => match &self.refused {
                        Some(e) => Err(e.clone()),
                        None => Ok(Some(x)),
                    },
                    Err(e) => {
                        self.refuse(e.clone());
                        Err(e)
                    }
                }
            }
            // (lane aibody16) the follow the shot-at state covered: func_005F6350(3) from SIGNAL_2's saves (the stance and
            // bit 2 handed back, SetAiMode(mode), func_00570F90(speed)), the own part, CAiSFollow::OnSignal(3): SetAiMode(6),
            // the host's path flag, UpdatePhase(0) and SetDoAiMapCollide(false) ([`Effect::FollowSignal`]`(3)`)
            Some(crate::stack::FOLLOW) if self.follow_covered.is_some() => {
                let r = (|| -> Result<(i32, bool), String> {
                    let cov = self.follow_covered.take().ok_or("func_005F6350(3): the follow's saves not kept")?;
                    let (Some(stance), Some(bit2)) = (cov.stance, cov.bit2) else {
                        return Err("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into());
                    };
                    self.set_ai_mode(c, cov.mode, top);
                    if !self.speed_factor(c, cov.speed) {
                        return Err("func_00570F90: data_0066AD00 / data_00650020 not read".into());
                    }
                    self.effects.push(Effect::StackSignal(3));
                    self.own_signal_goal(3);
                    self.set_ai_mode(c, 6, top);
                    self.effects.push(Effect::FollowSignal(3));
                    if let Some(st) = self.stack.as_mut() {
                        st.update(false);
                    }
                    Ok((stance, bit2))
                })();
                match r {
                    Ok(x) => match &self.refused {
                        Some(e) => Err(e.clone()),
                        None => Ok(Some(x)),
                    },
                    Err(e) => {
                        self.refuse(e.clone());
                        Err(e)
                    }
                }
            }
            Some(t) => {
                let e = format!("CAiStateStack::Pop of the target: SIGNAL_3 to state {t} under it (its OnSignal(3) not written)");
                self.refuse(e.clone());
                Err(e)
            }
        }
    }

    /// Lane aistate2: CAiStateStack::Pop (OVL2 0x5F7C40) of the script, the stack's only state, as CAiStateStack::Tick
    /// (0x5F8030) makes it when the script's Tick answers AI_DONE (Result(): m_done = AI_DONE; Tick then returns
    /// AI_FINISHED, so StateTick's AI_RUNNING part -- the response seeing-off, m_14's 0x10 range test -- is skipped and
    /// only its kind-3 removal is asked: none on an empty stack). CAiState::Signal(SIGNAL_1) (0x5F6FA0):
    /// func_005F6350(1) -- SetDebug(false); the script's own stack PopAll'd (empty: the script pushes none); func_005F6190
    /// -- m_54 is Reset's -1 (only func_005F6100's keep sets it, the response states'): nothing; the own-stack part
    /// ([`Effect::StackSignal`]`(1)`: m_signalled, SetTrigger(false) twice, SetDesiredStance(2, 0, true), then
    /// ClearGoal(GOAL_NONE) and SetAiBit2(false)); CAiSScript::OnSignal(1): func_002707C0(m_58, false) when m_58 is set and
    /// (!m_keep_anim -- OnSignal(4)'s false -- or dead) -- CZAnim::Stop, which returns at once unless the anim Running:
    /// the Tick answered done only with no anim or one not running, so nothing; BindAnimSet(m_530, false) unless
    /// AiBit6 (m_aibit6: the constructor's false, set only for an ACTIVATE's push -- restored after -- and a CQB anim,
    /// which refuses the controller) -- a no-op while the body's set is still m_530 (`set == m_animset && !force`), so
    /// refused once an ai::SETANIMSET moved it ([`Ctl::animset_moved`]). Then data_0044D630/628 (1, AI_DONE: read
    /// only by a SIGNAL_3 under it -- none, the stack now empty), the state deleted, func_005F7470(this, ai, 1): the
    /// empty stack's words (m_c -1, m_10 0, m_14 2). Held by `tests/script_pop.rs` on the records' script pops.
    pub fn pop_script(&mut self) {
        if !self.stack.as_ref().is_some_and(|s| s.kinds.len() == 1 && s.kinds[0] == crate::stack::SCRIPT) {
            return self.refuse("CAiStateStack::Pop: the script not the stack's only state (the state under it not kept)".into());
        }
        self.debug = false;
        self.effects.push(Effect::StackSignal(1));
        self.own_signal_goal(1);
        if self.animset_moved {
            return self.refuse(
                "CAiSScript::OnSignal(1): BindAnimSet(m_530) -- an ai::SETANIMSET moved the body's set (not run here)".into(),
            );
        }
        if let Some(st) = self.stack.as_mut() {
            st.kinds.clear();
            st.update(false);
        }
        self.script = None;
    }

    /// Lane aistate2: CSealCtrlAi::AnimSignal(anim, sig) (OVL2 0x562030; ai::SIGNAL's CTSignal::Tick). Signals 1, 2, 3
    /// and 6 go to every state's Virtual0C, the bottom first (the stack's reverse iterator); 4 pushes SUSPENDED (18)
    /// and 5 pops it; then func_005F7470 (the words: unchanged by 1-3 and 6). Written for the stacks the free mission
    /// has -- one state: the script's Virtual0C (0x5F3FF0: on its own anim, 1 ends it -- m_58 = 0, so its next Tick
    /// answers done and pops it --, 2 holds and 3 lets go, m_5f 255 either way; `sim::script::apply`'s AnimEvent, held
    /// by `tests/script_record.rs`'s SV lines), or a state without one of its own (CAiState::Virtual0C 0x5F6050:
    /// only a script found on the stack, on that anim, told 2, makes it inactive -- with the state alone, nothing;
    /// CAiSAction has its own: refused). An empty stack takes nothing. 4 and 5 (SUSPENDED's push: Signal(2) to the
    /// state under it, CanPushAiState; its pop: Signal(3)) are refused.
    pub fn anim_signal(&mut self, anim: Option<usize>, sig: i32) {
        if self.refused.is_some() {
            return;
        }
        let Some(st) = self.stack.as_ref() else {
            return self.refuse(format!("CSealCtrlAi::AnimSignal({sig}): the state stack not computed"));
        };
        match sig {
            1 | 2 | 3 | 6 => {}
            4 | 5 => return self.refuse(format!("CSealCtrlAi::AnimSignal({sig}): SUSPENDED's push / pop (not run here)")),
            _ => return,
        }
        if st.kinds.len() > 1 {
            return self.refuse(format!("CSealCtrlAi::AnimSignal({sig}): a stack of {} states (only one kept)", st.kinds.len()));
        }
        match st.kinds.first().copied() {
            None => {}
            Some(crate::stack::SCRIPT) => {
                let Some(k) = self.script.as_mut() else {
                    return self.refuse(format!("CAiSScript::Virtual0C({sig}): the script's words not kept"));
                };
                let own = match (k.anim, anim) {
                    (None, _) => false,
                    (Some(a), Some(b)) => a == b,
                    (Some(_), None) => return self.refuse(format!("CAiSScript::Virtual0C({sig}): the signalling anim not known")),
                };
                if own && sig == 1 {
                    k.anim = None;
                }
                crate::script::apply(&mut k.f, &crate::script::Op::AnimEvent { sig, own });
            }
            Some(crate::stack::ACTION) => return self.refuse(format!("CAiSAction::Virtual0C({sig}): not written")),
            Some(_) => {}
        }
        if let Some(st) = self.stack.as_mut() {
            st.update(false);
        }
    }

    /// `AiStateIs(kind)`, or `None` with the stack not known.
    pub fn state_is(&self, kind: i32) -> Option<bool> {
        self.stack.as_ref().map(|s| s.is(kind))
    }

    /// CSealCtrlAi::SetAiMode (OVL2 0x56CBF0). `top`: func_0054F6E0(seal, true, true, true) -- the SEAL on top
    /// of something -- when the host computes it.
    pub fn set_ai_mode(&mut self, c: &Consts, mut mode: u8, top: Option<bool>) {
        let old = self.mode;
        let Some(s9) = self.state_is(9) else {
            return self.refuse(format!("SetAiMode({mode}): AiStateIs(9) -- the state stack is not computed"));
        };
        if mode != 7 && s9 {
            mode = 6;
        } else {
            let Some(top) = top else {
                return self.refuse(format!("SetAiMode({mode}): func_0054F6E0 (the top test) not computed"));
            };
            if top {
                mode = 7;
            } else if old == 7 {
                return self.refuse(format!("SetAiMode({mode}) from mode 7: m_440 not kept"));
            }
        }
        if old == mode {
            return;
        }
        match old {
            6 if mode != 7 && s9 => return,
            // case 3: func_005629B0's test, its result unused
            7 => return self.refuse(format!("SetAiMode({mode}) leaving mode 7: the AI-map collision and the path's deploy")),
            _ => {}
        }
        match mode {
            // (lane n48) ZeroThrottles: SetThrottle 0-3 to 0 and m_throttle zeroed -- StopThrottles(false)'s words, applied
            // by the host at once (cb-shoot-3 1470: SEAL 7's ai::HOLD in the walk; the record's next PreTick starts from
            // thg 0 and its body stops turning)
            6 | 2 => {
                self.throttles_rest = Some(true);
                self.effects.push(Effect::StopThrottles);
            }
            // func_0056C080(&CAiMapLoc::invalid): the host's path's leg (lane aigoto: `Effect::Deploy`)
            3 => self.effects.push(Effect::Deploy),
            1 => {
                self.throttles_rest = Some(false);
                self.m_3fc = Some(c.glance);
            }
            7 => return self.refuse("SetAiMode(7): the AI-map collision bits".into()),
            _ => {}
        }
        self.mode = mode;
        self.m_3f8 = 0;
        self.mode_prev = old;
    }

    /// CSealCtrlAi::RestoreAiMode (OVL2 0x56D090): SetAiMode(m_3f5), then m_3f5 = 1.
    pub fn restore_ai_mode(&mut self, c: &Consts, top: Option<bool>) {
        let m = self.mode_prev;
        self.set_ai_mode(c, m, top);
        self.mode_prev = 1;
    }

    /// CSealCtrlAi::SetSleeping (OVL2 0x56D0C0).
    pub fn set_sleeping(&mut self, c: &Consts, on: bool, top: Option<bool>) {
        if on == self.asleep {
            return;
        }
        if self.snoozing {
            if on {
                // SetSnoozing(false): not modelled (its own words)
                return self.refuse("SetSleeping: SetSnoozing(false)".into());
            }
            return;
        }
        if on {
            self.entity_on = false;
            self.asleep = true;
            self.signal(5);
        } else {
            self.entity_on = true;
            self.set_ai_mode(c, 1, top);
            self.asleep = false;
            self.signal(6);
        }
        // m_stamp.Reset(), UpdateEventMask(): the stamp's and the event mask's own words (not kept here)
    }

    /// CAiState::Signal(&m_stateStack, sig, ai) (OVL2 0x5F7420 over 0x5F6FA0) for SetSleeping's 5 and 6. Lane ai6:
    /// the two fall through the first switch (cases 0-4), then the own stack's part ([`Effect::StackSignal`]),
    /// then the top state's OnSignal -- written for the follow (CAiSFollow::OnSignal 0x5FDF80: no case 5 or 6)
    /// and the suspended state (0x5F1E40: 5 clears its m_nodeActive, 6 reads the node's and the target-list flags back
    /// and shuts the node: `Effect::NodeActive(false)` -- its own words are read only by its pop, which this side
    /// refuses with the state's words not kept). The script state's (0x5F3BA0: Pause/ResumeSequence of
    /// get_aiseq(m_mode) on its m_58) and every other state's are refused.
    fn signal(&mut self, sig: i32) {
        let top = match &self.stack {
            // CAiState::Signal over an empty stack does nothing
            Some(s) if s.kinds.is_empty() => return,
            Some(s) => s.top(),
            None => return self.refuse(format!("CAiState::Signal({sig}): the state stack is not computed")),
        };
        self.effects.push(Effect::StackSignal(sig));
        self.own_signal_goal(sig);
        match (top, sig) {
            (crate::stack::FOLLOW, 5 | 6) => {}
            (crate::stack::SUSPENDED, 5) => {}
            (crate::stack::SUSPENDED, 6) => self.effects.push(Effect::NodeActive(false)),
            // CAiSScript::OnSignal 5 / 6 (0x5F3BA0): Pause / ResumeSequence(get_aiseq(m_mode)) on m_58 (lane ai7)
            (crate::stack::SCRIPT, 5 | 6) => match &self.script {
                Some(k) => {
                    if let Some(anim) = k.anim {
                        let op = if sig == 5 { SeqOp::Pause } else { SeqOp::Resume };
                        let name = aiseq(k.f.w.mode).to_string();
                        self.effects.push(Effect::Seq { anim, op, name });
                    }
                }
                None => self.refuse(format!("CAiSScript::OnSignal({sig}): the script's words (m_58, m_mode) not kept")),
            },
            _ => self.refuse(format!("CAiState::Signal({sig}): state {top}'s OnSignal not written")),
        }
    }
}

/// An entity as the tasks find it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ent {
    pub id: u32,
    /// the host's SEAL index, when the entity is a SEAL (ENT_TYPE_SEAL)
    pub seal: Option<usize>,
    /// m_bit13: asked by name each time
    pub bit13: bool,
}

/// Lane ai27: ai::STATE's RUSH pushed on SEAL `d` -- CAiSRush::OnSignal(0) (SetStance(STAND) through the host, m_time,
/// the flags, the timer's two draws: [`crate::rush::Rush::begin`]), the stack's clock zeroed (SIGNAL_0's own part),
/// then CTState's words: the timer (0x1C), the range (0x20), the flags (0x14) | 0x20, and SetTarget -- the entity the
/// task names (0x2C) when a SEAL, else the own target's SEAL when valid, else the player when an enemy of `d`.
fn rush_push(c: &Consts, h: &mut dyn Host, d: usize, block: &[u8]) -> Result<(), String> {
    let _ = c;
    match h.ai_stance(d, 0) {
        Some(r) => {
            r?;
        }
        None => return Err("CAiSRush::OnSignal(0): SetStance(STAND) not this host's".into()),
    }
    let mut r = crate::rush::Rush::begin(&mut || h.rand());
    need(block, 0x2C, "STATE (the rush's words)")?;
    r.task(rdf(block, 0x1C), rdf(block, 0x20), rd32(block, 0x14));
    let name: Vec<u8> = block.get(0x2C..).unwrap_or(&[]).iter().take_while(|&&b| b != 0).copied().collect();
    let named = if name.is_empty() { None } else { h.entity_by_name(&name).and_then(|e| e.seal) };
    let target = match named {
        Some(t) => Some(t),
        None => match h.own_target_seal(d) {
            Some(Ok(Some(t))) => Some(t),
            Some(Ok(None)) => h.player_seal().filter(|&p| h.seal_team(p) & h.seal_team(d) == 0),
            Some(Err(e)) => return Err(format!("the rush's SetTarget: {e}")),
            None => return Err("the rush's SetTarget: func_0060A850(m_67c) not this host's".into()),
        },
    };
    r.set_target(target.map(|t| t as u32));
    let ai = h.ctl(d).ok_or("the rush pushed on a SEAL with no AI")?;
    ai.stack_timer = 0.0;
    ai.srush = Some(r);
    Ok(())
}

/// What the task commands ask of the game around them.
pub trait Host {
    /// TASK_SEAL's find: the `index`'th SEAL argument (type ai::SELECT) of the running anim, its SEAL.
    fn arg_seal(&mut self, index: i32) -> Option<usize>;
    /// the running anim's name `i` (a TASK_ENT's), and the running anim's own name
    fn anim_name(&self, i: u16) -> Option<Vec<u8>>;
    fn anim(&self) -> String;
    /// the entity list (GetEntity by name, GetEntityById)
    fn entity_by_name(&self, name: &[u8]) -> Option<Ent>;
    fn entity_by_id(&self, id: u32) -> Option<Ent>;
    /// the SEALs: how many, each one's team mask and controller (`None`: a controller with no AI -- the
    /// player's); `Err` where whether the SEAL has an AI is not known
    fn seal_count(&self) -> usize;
    fn seal_team(&self, s: usize) -> u32;
    fn ctl(&mut self, s: usize) -> Option<&mut Ctl>;
    /// a remote SEAL (none in a single-player mission)
    fn is_remote(&self, _s: usize) -> bool {
        false
    }
    /// func_0054F6E0(seal, true, true, true), when computed
    fn on_top(&mut self, _s: usize) -> Option<bool> {
        None
    }
    /// the game's rand()
    fn rand(&mut self) -> i32;
    /// (lane snd6) CTSound::Tick's play, observed: the sound `name` on the SEAL `s` (None: the
    /// broadcast with no entity), `sitrep` its mode made 2, `flat` played as PlaySound (broadcast or
    /// the player's) rather than at the SEAL. The sound side's only: nothing here reads it back.
    /// `unknown_max`: the alertness bound when this side's GetAiAware is not known (`aware` None): the host's
    /// sound side may answer it from its own view of the controller.
    fn sound_play(&mut self, _s: Option<usize>, _name: &[u8], _sitrep: bool, _flat: bool, _unknown_max: Option<u8>) {}
    /// lane aistate2: the running anim as the host indexes it (the script's m_58 is compared with it); `None`: not
    /// known
    fn anim_index(&self) -> Option<usize> {
        None
    }
    /// lane aigoto: CSealCtrlAi::SetRoute on the AI's own path (one cell or the list, packed as the task's words) --
    /// `ok`, its SetAiMode(3) the caller's; `None`: the path is not this host's (refused)
    fn goto_route(&mut self, _s: usize, _cells: &[u32]) -> Option<Result<bool, String>> {
        None
    }
    /// lane aigoto: func_005DB8F0's stance -- SetStanceDelayed(STAND, -1) when `stand`, else ChangeStanceDelayed(PRONE,
    /// STAND, -1) (a draw from the stream for the delay when it asks)
    fn goto_stance(&mut self, _s: usize, _stand: bool) -> Option<Result<(), String>> {
        None
    }
    /// lane aigoto: func_005628F0 on the AI's path (the route given up)
    fn goto_route_end(&mut self, _s: usize) -> Option<Result<(), String>> {
        None
    }
    /// lane aibody6: CSealCtrlAi::SetStance(stance) (OVL2 0x5631A0: m_stance_asked, m_280 0, DoSetStance 0x562B70) on the
    /// host's controller words -- `Ok(state)` the body's m_desiredState DoSetStance asks (`None`: unchanged); `None`: not
    /// this host's (refused)
    /// lane ai27: the rush's SetTarget past a task naming no SEAL -- func_0060A850(m_67c) and its entity's SEAL (`Ok(Some)`
    /// a valid own target's, `Ok(None)` none valid); `None`: not this host's (refused)
    fn own_target_seal(&mut self, _s: usize) -> Option<Result<Option<usize>, String>> {
        None
    }
    /// lane ai27: ftsGetPlayer() (its SEAL index), `None` none
    fn player_seal(&self) -> Option<usize> {
        None
    }
    fn ai_stance(&mut self, _s: usize, _stance: i32) -> Option<Result<Option<i32>, String>> {
        None
    }
    /// lane aigoto2: the controller's m_stance and m_aibit2 as func_005F6350(2) saves them, when kept
    fn stance_bits(&mut self, _s: usize) -> Option<(i32, Option<bool>)> {
        None
    }
    /// lane aigoto2: CAiSFollow::OnSignal(1) on the host's follow words -- AbortPathPlan, the path's m_20 bit 0 and
    /// m_1c bit 3 cleared, its template dropped, SetDoAiMapCollide(true), a prone SEAL SetStance(1) (refused there)
    fn follow_end(&mut self, _s: usize) -> Option<Result<(), String>> {
        None
    }
    /// lane ai8: an ai::STATE FOLLOW push naming a SEAL -- CAiSFollow::OnSignal(SIGNAL_0) (SetAiMode(6), func_005628F0,
    /// the path's SetFlags(1, 0), SetDoAiMapCollide(false), m_68, the flags, m_6c 8) and CTState's SetOffset(cells)
    /// (m_5c, UpdateOffsetLength) on the host's follow words. The controller's words may already be made by then (the
    /// push's own func_005F6350 saves read them through `stance_bits`: the mover's, offset [0, 0], leg mode 1) --
    /// corpseC SEAL 7 behind SEAL 6, the record's `off -2 2` and `mode 6`
    fn follow_begin(&mut self, _s: usize, _cells: [i32; 2]) -> Result<(), String> {
        Ok(())
    }
    /// lane aigoto2: func_005F6350(3)'s SetStanceDelayed(stance, -1) (a draw for the delay when it asks) and
    /// SetAiBit2(bit2) on the host's stance words
    fn stance_restore(&mut self, _s: usize, _stance: i32, _bit2: bool) -> Option<Result<(), String>> {
        None
    }
    /// func_005629B0: the AI's path free (in none of the planning states 1-3 nor a held 4), when computed
    fn path_free(&mut self, _s: usize) -> Option<bool> {
        None
    }
    /// func_00555890: the AI's byte at 0x5BC (GOTO's re-route in mode 2), when computed
    fn ai_5bc(&mut self, _s: usize) -> Option<i8> {
        None
    }
    /// whether the AI's state is the script's (AI_STATE_SCRIPT on top), when computed
    fn in_script(&mut self, s: usize) -> Option<bool> {
        self.ctl(s).and_then(|c| c.stack.as_ref().map(|st| st.is(AI_STATE_SCRIPT)))
    }
    /// the SEAL's top blend's m_animType (-1: no blend), when computed
    fn top_anim(&mut self, _s: usize) -> Option<i32> {
        None
    }
    /// the SEAL's m_health, when computed
    fn health(&mut self, _s: usize) -> Option<f32> {
        None
    }
    /// the SEAL's GetAiAware, when computed
    fn aware(&mut self, _s: usize) -> Option<i32> {
        None
    }
    /// the SEAL alive (m_isAlive), when computed
    fn alive(&mut self, _s: usize) -> Option<bool> {
        None
    }
    /// CSealCtrlAi::InGroup (the AI in a unit's group: `m_group != 0`), when computed -- the controller's
    /// [`Ctl::group`] by default
    fn in_group(&mut self, s: usize) -> Option<bool> {
        self.ctl(s).and_then(|c| c.group)
    }
    /// LOOKAT's point (kind 1) or entity (kind 2) look: SetLookPosW's answer, when computed
    fn look_at(&mut self, _s: usize, _kind: u8, _pos: [f32; 3], _ent: Option<Ent>) -> Option<bool> {
        None
    }
    /// ai::PAINT on the AI maps (CAiMaps::Tile / SetRegionType): `Err` where the maps are not this side's
    fn paint(&mut self, _loc: u32, _value: u16, _flags: u32, _mode: u8) -> Result<(), String> {
        Err("ai::PAINT: the AI maps are not kept here".into())
    }
}

/// AI_STATE_SCRIPT (seal_aistate's kind)
pub const AI_STATE_SCRIPT: i32 = 1;

fn rd32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn rd16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn rdf(b: &[u8], o: usize) -> f32 {
    f32::from_bits(rd32(b, o))
}
fn wr32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn need(b: &[u8], n: usize, what: &str) -> Result<(), String> {
    if b.len() < n { Err(format!("ai::{what}: the block is {} bytes, the command reads {n}", b.len())) } else { Ok(()) }
}

thread_local! {
    static ENT_NO_WRITE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// TASK_ENT::Get at `o` in the block (writing its type and id back as the game does).
fn ent_get(b: &mut [u8], o: usize, h: &mut dyn Host) -> Option<Ent> {
    match rd16(b, o) {
        1 => {
            let n = h.anim_name(rd16(b, o + 2)).and_then(|n| h.entity_by_name(&n));
            if ENT_NO_WRITE.with(|x| x.get()) {
                return n;
            }
            wr32(b, o + 4, n.map_or(u32::MAX, |e| e.id));
            let by_id = !n.is_some_and(|e| e.bit13);
            b[o..o + 2].copy_from_slice(&(if by_id { 2u16 } else { 1 }).to_le_bytes());
            n
        }
        2 => h.entity_by_id(rd32(b, o + 4)),
        _ => None,
    }
}

/// TASK_ENT::GetTyped(ENT_TYPE_SEAL): the SEAL.
fn ent_seal(b: &mut [u8], o: usize, h: &mut dyn Host) -> Option<usize> {
    ent_get(b, o, h).and_then(|e| e.seal)
}

/// The SEAL's AI (`SealAi`): its controller has one.
fn has_ai(h: &mut dyn Host, s: Option<usize>) -> bool {
    s.is_some_and(|s| h.ctl(s).is_some())
}

/// A command's Begin (`CZAnimMain::CmdTick` on its first frame). `block`: the command's bytes.
pub fn begin(ty: u16, block: &mut [u8], c: &Consts, h: &mut dyn Host) -> Result<(), String> {
    if matches!(ty, GOTO | ANIMATE | LOOKAT | STANCE | SOUND) {
        return begin2(ty, block, c, h);
    }
    if ty == HOLD {
        // CTHold::Begin (OVL2 0x5D90E0): the wait drawn (Rfloat's operator float), the AI held in mode 2
        need(block, 0x14, "HOLD")?;
        let seal = h.arg_seal(rd32(block, 4) as i32);
        if let Some(s) = seal
            && h.ctl(s).is_some()
        {
            let r = [rdf(block, 8), rdf(block, 12)];
            let t = if r[1] == 0.0 { r[0] } else { r[0] + r[1] * (4.656_613e-10f32 * h.rand() as f32) };
            wr32(block, 0x10, t.to_bits());
            if t != 0.0 {
                let top = h.on_top(s);
                h.ctl(s).unwrap().set_ai_mode(c, 2, top);
            }
        }
        return Ok(());
    }
    if runs(ty) {
        return Ok(());
    }
    Err(format!("ai::{}'s Begin: not run here", name(ty).unwrap_or("?")))
}

/// A command's End (CmdTick, once done).
pub fn end(ty: u16, block: &mut [u8], c: &Consts, h: &mut dyn Host) -> Result<(), String> {
    if matches!(ty, GOTO | ANIMATE | LOOKAT | STANCE | SOUND) {
        return end2(ty, block, c, h);
    }
    if ty == HOLD {
        // CTHold::End: RestoreAiMode unless the timer is -1
        need(block, 0x14, "HOLD")?;
        if let Some(s) = h.arg_seal(rd32(block, 4) as i32)
            && h.ctl(s).is_some()
            && rdf(block, 0x10) != -1.0
        {
            let top = h.on_top(s);
            h.ctl(s).unwrap().restore_ai_mode(c, top);
        }
    }
    Ok(())
}

/// A command's Tick: done, `dt` the time left.
pub fn tick(ty: u16, block: &mut [u8], dt: &mut f32, c: &Consts, h: &mut dyn Host) -> Result<bool, String> {
    need(block, 8, name(ty).unwrap_or("?"))?;
    ENT_NO_WRITE.with(|x| x.set(c.neg.ent_no_write));
    let dt_in = *dt;
    let r = tick1(ty, block, dt, c, h);
    if c.neg.dt_kept && matches!(ty, DEBUG | COMM | SIGNAL) {
        *dt = dt_in;
    }
    r
}

/// Lane aistate2: the single-player squad a SEAL is put in -- CSealUnit::InitalizeSealUnit (OVL2 0x5EC9F0) with no
/// squad given, over CreateSinglePlayerUnits' squads (1, 2, 3, 28, 17, 18, 4, 29, 5-15: each made, so every lookup
/// finds one): team bit 3 squad 3, bit 2 squad 2, bit 28, bit 17, bit 18, else the first of bits 5-15, else 4.
/// (n50 WIP 39) `CSealCtrlAi::SetAiBit2(on)` (seal_ai.cpp, OVL2): false whatever is asked for a SEAL whose team has 0x20000
/// or 0x4000000 (a friend or a hostage: the player's squad's 0x84000006 has the second) -- or with no item in hand
/// (`m_kit.GetCurItem()`, not carried: every AI the records meet here holds one). corpseC 1562: able2's hide plan's hold
/// asks SetAiBit2(true) and its PathFollowTick then takes the leg's turn, not the goal's walk.
pub fn ai_bit2(on: bool, team: u32) -> bool {
    on && team & 0x0002_0000 == 0 && team & 0x0400_0000 == 0
}

pub fn sp_unit_of(team: u32) -> u32 {
    if team & 8 != 0 {
        3
    } else if team & 4 != 0 {
        2
    } else if team & 0x1000_0000 != 0 {
        28
    } else if team & 0x2_0000 != 0 {
        17
    } else if team & 0x4_0000 != 0 {
        18
    } else {
        (5..16).find(|&i| team & (1 << i) != 0).unwrap_or(4)
    }
}

/// Lane aistate2: CSealUnit::GetUnitByTeam(n)->IssueCommand(seal, 27 or 28, 0, false) (OVL2 0x5E8E10) offline, as
/// CTComm::Tick (0x5DE2F0) calls it after its own SetSleeping loop. Offline (func_005750A0 false) RadioCommand takes
/// nothing; HandleSupport takes everything of squad 29 (its cases 21/22 only: 27/28 do nothing); func_005EB190's hand
/// signal has no case for 27/28 (HANDSIGNAL_NULL); 27/28 are neither move nor front orders (m_commands kept); the
/// parent's CommandNotifyFromChild has only case 4; m_a4 is kept. Then the default case: each SEAL of the squad but
/// the task's gets CZSealBody::IssueCommand -> its controller's OnCommand (an AI's, seal_command.cpp 0x58FBE0: 27/28
/// SetSleeping(cmd == 28) -- a second time, after CTComm's own loop) and m_order_flag (the body's, not kept); then
/// each squad under it (squad 1's 2 and 3) the same. Membership is [`sp_unit_of`] over the SEALs' teams (no SEAL
/// leaves a squad in the free mission: no death, no rescue). Refused: squads 17 and 18 (the reticule's SEAL, the
/// team's walk), squad 1 with order 8's relay (not these), a member with no AI (the player's OnCommand).
fn unit_command(n: u32, cmd: u16, seal: Option<usize>, c: &Consts, h: &mut dyn Host) -> Result<(), String> {
    if n == 29 {
        return Ok(());
    }
    if n == 17 || n == 18 {
        return Err(format!("CSealUnit::IssueCommand({cmd}) on squad {n}: the reticule's SEAL / the team's walk (not run here)"));
    }
    for s in 0..h.seal_count() {
        if Some(s) == seal || sp_unit_of(h.seal_team(s)) != n {
            continue;
        }
        let top = h.on_top(s);
        match h.ctl(s) {
            Some(ai) => ai.set_sleeping(c, cmd == 28, top),
            None => return Err(format!("CSealUnit::IssueCommand({cmd}): squad {n}'s SEAL {s} has no AI (its controller's OnCommand not run here)")),
        }
    }
    if n == 1 {
        for sub in [2, 3] {
            unit_command(sub, cmd, seal, c, h)?;
        }
    }
    Ok(())
}

fn tick1(ty: u16, block: &mut [u8], dt: &mut f32, c: &Consts, h: &mut dyn Host) -> Result<bool, String> {
    let seal = h.arg_seal(rd32(block, 4) as i32);
    if matches!(ty, GOTO | ANIMATE | PARAM | LOOKAT | SETANIMSET | SOUND | STATE | PAINT | STANCE) {
        return tick2(ty, block, dt, c, h);
    }
    match ty {
        SETMODE => {
            // CTSetMode::Tick (OVL2 0x5D2480): the mode set, or for none the AI put to sleep
            need(block, 0xC, "SETMODE")?;
            let Some(s) = seal else {
                *dt = 0.0;
                return Ok(true);
            };
            let flags = rd32(block, 8);
            let mode = (flags & 0xFFFF) as u8;
            let top = h.on_top(s);
            if let Some(ai) = h.ctl(s) {
                if mode == 0 {
                    if c.neg.setmode_no_sleep {
                    } else if (!ai.has_respawned && flags & 0x20000 == 0) || flags & 0x10000 != 0 {
                        ai.set_sleeping(c, true, top);
                    }
                } else {
                    ai.set_ai_mode(c, mode, top);
                }
            }
            Ok(true)
        }
        DEBUG => {
            // CTDebug::Tick (OVL2 0x5DD620): the bit cleared either way
            let Some(s) = seal else {
                *dt = 0.0;
                return Ok(true);
            };
            if let Some(ai) = h.ctl(s) {
                ai.debug = false;
            }
            Ok(true)
        }
        COMM => {
            // CTComm::Tick: 27/28 wake or put to sleep every AI SEAL of the team, then the unit's command
            need(block, 0xE, "COMM")?;
            let team = rd32(block, 8);
            let cmd = rd16(block, 0xC);
            if cmd != 0 {
                if cmd == 27 || cmd == 28 {
                    for s in 0..h.seal_count() {
                        if (1u32.wrapping_shl(team)) & h.seal_team(s) != 0 {
                            let top = h.on_top(s);
                            if let Some(ai) = h.ctl(s) {
                                ai.set_sleeping(c, cmd == 28, top);
                            }
                        }
                    }
                }
                // the unit's IssueCommand (CSealUnit::GetUnitByTeam(team)->IssueCommand(seal, cmd, 0, false)): lane
                // aistate2 -- 27 and 28 (the wake and the sleep) through `unit_command`; any other refused
                if (cmd == 27 || cmd == 28) && !c.neg.comm_unit_skipped {
                    unit_command(team, cmd, seal, c, h)?;
                } else if cmd != 27 && cmd != 28 {
                    for s in 0..h.seal_count() {
                        if (1u32.wrapping_shl(team)) & h.seal_team(s) != 0
                            && let Some(ai) = h.ctl(s)
                        {
                            ai.effects.push(Effect::Command { team, cmd });
                            ai.refuse(format!("CSealUnit::IssueCommand({cmd}) (the unit's command: not run here)"));
                        }
                    }
                }
            }
            *dt = 0.0;
            Ok(true)
        }
        SIGNAL => {
            // CTSignal::Tick (OVL2 0x5D16E0)
            need(block, 0x14, "SIGNAL")?;
            let mut dest = seal;
            if rd16(block, 0xC) != 0 {
                dest = ent_seal(block, 0xC, h);
                // found twice more (the controller, the AI): by id from here on
                let _ = ent_seal(block, 0xC, h);
                let _ = ent_seal(block, 0xC, h);
            }
            if has_ai(h, dest) {
                let anim = h.anim();
                let idx = h.anim_index();
                let ai = h.ctl(dest.unwrap()).unwrap();
                let signal = rd32(block, 8) as i32;
                ai.effects.push(Effect::AnimSignal { anim, signal });
                ai.anim_signal(idx, signal);
            }
            *dt = 0.0;
            Ok(true)
        }
        HOLD => {
            // CTHold::Tick (OVL2 0x5D8F60)
            need(block, 0x14, "HOLD")?;
            if !has_ai(h, seal) {
                *dt = 0.0;
                return Ok(true);
            }
            let t = rdf(block, 0x10);
            let done = t <= 0.0;
            if !done && !c.neg.hold_no_rundown {
                wr32(block, 0x10, (t - *dt).to_bits());
            }
            *dt = 0.0;
            Ok(done)
        }
        INSTATE => {
            // CTInState::Tick (OVL2 0x5D8840): the AI's state, or anywhere on its stack
            need(block, 0x14, "INSTATE")?;
            let mut s = seal;
            if rd16(block, 0xC) != 0 {
                s = ent_seal(block, 0xC, h);
            }
            let w = rd32(block, 8);
            let (state, whole) = ((w & 0x7FFF_FFFF) as i32, w >> 31 != 0);
            let Some(s) = s else { return Ok(false) };
            let remote = h.is_remote(s);
            match h.ctl(s) {
                Some(ai) => {
                    let Some(st) = &ai.stack else {
                        return Err(format!("ai::INSTATE {state}: the SEAL's state stack is not computed"));
                    };
                    Ok(if whole && !c.neg.instate_top_only { st.m10 & 1u32.wrapping_shl(state as u32) != 0 } else { st.is(state) })
                }
                None if remote => Err("ai::INSTATE: a remote SEAL's network state".into()),
                None => Ok(false),
            }
        }
        _ => Err(format!("ai::{}: not run here", name(ty).unwrap_or("?"))),
    }
}

fn rd8(b: &[u8], o: usize) -> u8 {
    b[o]
}
fn wrf(b: &mut [u8], o: usize, v: f32) {
    wr32(b, o, v.to_bits());
}

/// Rfloat's `operator float` (RollTime): `r[0]`, plus `r[1]` times a draw's fraction when `r[1]` is not zero.
fn rfloat(b: &[u8], o: usize, h: &mut dyn Host) -> f32 {
    let r = [rdf(b, o), rdf(b, o + 4)];
    if r[1] == 0.0 { r[0] } else { r[0] + r[1] * (4.656_613e-10f32 * h.rand() as f32) }
}

/// The handlers' "dest": the task's SEAL, or with a TASK_ENT named (`o`) that entity's SEAL -- found three times
/// over, as the decomp's (the find by name the first time, by id after).
fn dest_seal(block: &mut [u8], o: usize, seal: Option<usize>, h: &mut dyn Host) -> Option<usize> {
    if rd16(block, o) != 0 {
        let d = ent_seal(block, o, h);
        let _ = ent_seal(block, o, h);
        let _ = ent_seal(block, o, h);
        d
    } else {
        seal
    }
}

/// TaskRand: `rand() % (n + 1)`, none drawn for 0.
fn task_rand(n: u32, h: &mut dyn Host) -> u32 {
    if n == 0 { 0 } else { (h.rand() % (n as i32 + 1)) as u32 }
}

/// ai::GOTO's block: 0x8 the speed, 0xC the bits (0 the task's done-on-route, 1, 2-9 the cells' count, 14 waypts,
/// 15 regions), 0xE bit 0 the teleport, 0x10 the cells.
fn goto_setup(block: &mut [u8], c: &Consts, s: usize, h: &mut dyn Host) -> Result<bool, String> {
    // func_005DB8F0 (OVL2 0x5DB8F0)
    let w = rd16(block, 0xC) | 2;
    block[0xC..0xE].copy_from_slice(&w.to_le_bytes());
    let n = ((w >> 2) & 0xFF) as usize;
    let (waypts, region, teleport) = (w & 0x4000 != 0, w & 0x8000 != 0, rd8(block, 0xE) & 1 != 0);
    need(block, 0x10 + 4 * n.max(1), "GOTO")?;
    let cell = |i: usize| rd32(block, 0x10 + 4 * i);
    if region {
        // GetRegion and GetRandomLoc: the AI maps' regions and their draws -- not this side's
        return Err("ai::GOTO to a region's random cell: CAiMaps::GetRandomLoc (its draws) not computed".into());
    }
    let cells: Vec<u32> = if !waypts || n == 1 {
        let i = if n > 1 { task_rand(n as u32 - 1, h) as usize } else { 0 };
        vec![cell(i)]
    } else if teleport {
        vec![cell(n - 1)]
    } else {
        (0..n).map(cell).collect()
    };
    // lane aigoto: SetRoute on the host's path (its SetAiMode(3) on success), func_00570F90, SetAiMode(3), the stance
    // by the alert (SetStanceDelayed(stand) or ChangeStanceDelayed(prone, stand), -1: a draw when it asks), ClearLook(3)
    let speed = rdf(block, 8);
    // the teleport (func_00562A10: the SEAL put on the cell) is not written: the old refusal
    let route = if teleport { None } else { h.goto_route(s, &cells) };
    if std::env::var_os("AG_TRACE").is_some() {
        eprintln!("[ag] GOTO setup seal {s}: cells {cells:x?} teleport {teleport} waypts {waypts} -> {route:?}");
    }
    let Some(r) = route else {
        let ai = h.ctl(s).unwrap();
        ai.effects.push(Effect::Route { cells, teleport, speed });
        ai.refuse("ai::GOTO: SetRoute / the teleport, the speed, the stance and the look (the AI's path: not run here)".into());
        let top = h.on_top(s);
        h.ctl(s).unwrap().set_ai_mode(c, 3, top);
        return Ok(false);
    };
    let ok = match r {
        Ok(ok) => ok,
        Err(e) => {
            h.ctl(s).unwrap().refuse(e);
            return Ok(false);
        }
    };
    if ok {
        let top = h.on_top(s);
        h.ctl(s).unwrap().set_ai_mode(c, 3, top);
    }
    let top = h.on_top(s);
    let team = h.seal_team(s);
    let ai = h.ctl(s).unwrap();
    ai.speed_factor(c, speed);
    ai.set_ai_mode(c, 3, top);
    // m_26c: 4 for a hostage or a friend (team bits 0x4000000 / 0x20000), else 0 for an AI not a Navy SEAL
    let m26c4 = team & 0x0400_0000 != 0 || team & 0x0002_0000 != 0;
    let stand = m26c4 || ai.aware_band().0 < 2;
    if let Some(Err(e)) = h.goto_stance(s, stand) {
        h.ctl(s).unwrap().refuse(e);
    }
    // ClearLook(AIL_EVENT): drops only a look of mode 3 (a look mode not known stays not known)
    let ai = h.ctl(s).unwrap();
    if ai.look_mode == Some(3) {
        ai.look_mode = Some(0);
        // (lane ai28) its words (SetDefaultLookParams' draws) not made here: the carried look let go
        ai.look = None;
    }
    Ok(ok)
}

/// func_005F3FC0(script, ai, on): the script's m_bit3, then func_00555820(ai, 0) (the route's path cleared, a running
/// or planning route none: [`Effect::RouteClear`], the host's m_route).
fn script_bit3(ai: &mut Ctl, on: bool) {
    if let Some(k) = ai.script.as_mut()
        && ai.stack.as_ref().is_some_and(|st| st.top() == AI_STATE_SCRIPT)
    {
        k.bit3 = on;
        ai.effects.push(Effect::RouteClear(false));
    }
}

fn begin2(ty: u16, block: &mut [u8], c: &Consts, h: &mut dyn Host) -> Result<(), String> {
    need(block, 8, name(ty).unwrap_or("?"))?;
    let seal = h.arg_seal(rd32(block, 4) as i32);
    match ty {
        GOTO => {
            // CTGoto::Begin (OVL2 0x5DB730): bit 1 cleared, then the move set up
            need(block, 0x10, "GOTO")?;
            let Some(s) = seal.filter(|&s| h.ctl(s).is_some()) else { return Ok(()) };
            let w = rd16(block, 0xC) & !2;
            block[0xC..0xE].copy_from_slice(&w.to_le_bytes());
            if goto_setup(block, c, s, h)? {
                script_bit3(h.ctl(s).unwrap(), true);
            }
            Ok(())
        }
        ANIMATE => {
            // CTPlay::Begin (OVL2 0x5D3740): the two waits drawn, skip_end set, the state 0, the anim -1
            need(block, 0x30, "ANIMATE")?;
            if dest_seal(block, 0x24, seal, h).is_none() {
                return Ok(());
            }
            let a = rfloat(block, 8, h);
            wrf(block, 0x18, a);
            let b = rfloat(block, 0x10, h);
            wrf(block, 0x1C, b);
            block[0x23] |= 1;
            block[0x22] = 0;
            wr32(block, 0x2C, u32::MAX);
            Ok(())
        }
        LOOKAT => {
            // CTLookAt::Begin (OVL2 0x5D7380): the timer drawn, the look's taken bit cleared
            need(block, 0x30, "LOOKAT")?;
            if seal.is_none() {
                return Ok(());
            }
            let t = rfloat(block, 8, h);
            wrf(block, 0x10, t);
            block[0x18] &= !0x40;
            Ok(())
        }
        STANCE => {
            // CTStance::Begin (OVL2 0x5D09F0)
            need(block, 0x18, "STANCE")?;
            if let Some(s) = seal
                && let Some(ai) = h.ctl(s)
            {
                let (stance, peek) = (rd32(block, 0xC) as i32, rd32(block, 8) as i32);
                ai.effects.push(Effect::Stance { stance, peek });
                // lane aibody6: SetStance(m_stance) -- m_stance_asked, m_280 0, DoSetStance -- on the host's controller
                // words; SetDesiredStance(m_peek, infinite, true): forced, the body's m_desiredStance
                match h.ai_stance(s, stance) {
                    Some(Ok(state)) => h.ctl(s).unwrap().effects.push(Effect::BodyStance { state, peek }),
                    Some(Err(e)) => h.ctl(s).unwrap().refuse(e),
                    None => h.ctl(s).unwrap().refuse("ai::STANCE: SetStance / SetDesiredStance (the AI's stance: not run here)".into()),
                }
                let t = rdf(block, 0x10);
                wrf(block, 0x14, t);
            }
            Ok(())
        }
        SOUND => {
            // CTSound::Begin: started, bit 7 cleared, no instance
            need(block, 0x10, "SOUND")?;
            let w = (rd32(block, 8) | 0x100) & !0x80;
            wr32(block, 8, w);
            wr32(block, 0xC, 0);
            Ok(())
        }
        _ => unreachable!(),
    }
}

fn end2(ty: u16, block: &mut [u8], c: &Consts, h: &mut dyn Host) -> Result<(), String> {
    let seal = h.arg_seal(rd32(block, 4) as i32);
    match ty {
        GOTO => {
            // CTGoto::End (OVL2 0x5DB350): bit 1 set; with bit 0 the route given up
            let Some(s) = seal.filter(|&s| h.ctl(s).is_some()) else { return Ok(()) };
            let w = rd16(block, 0xC) | 2;
            block[0xC..0xE].copy_from_slice(&w.to_le_bytes());
            if w & 1 != 0 {
                match h.goto_route_end(s) {
                    Some(Ok(())) => script_bit3(h.ctl(s).unwrap(), false),
                    Some(Err(e)) => h.ctl(s).unwrap().refuse(e),
                    None => {
                        let ai = h.ctl(s).unwrap();
                        ai.effects.push(Effect::RouteEnd);
                        ai.refuse("ai::GOTO's End: func_005628F0 (the route given up: not run here)".into());
                    }
                }
            }
        }
        ANIMATE => {
            // CTPlay::End (OVL2 0x5D2AA0): the desired state cleared unless skip_end
            if let Some(d) = dest_seal(block, 0x24, seal, h)
                && block[0x23] & 1 == 0
                && let Some(ai) = h.ctl(d)
            {
                ai.effects.push(Effect::DesiredStateClear);
            }
        }
        LOOKAT => {
            // CTLookAt::End (OVL2 0x5D7290): a timed look cleared
            if let Some(s) = seal
                && block[0x18] & 0x10 != 0
                && let Some(ai) = h.ctl(s)
            {
                // (lane aibody16) CSealCtrl::ClearLook(AIL_EVENT) (seal_look.cpp 0x600D40): only a look of mode 3 is
                // dropped -- the defaults back, SetDefaultLookParams(AIL_NORMAL, changed)'s draws from the game's stream on
                // the carried words; another mode: nothing
                match ai.look_mode {
                    Some(3) => match (c.look, ai.look.is_some()) {
                        (Some(k), true) => {
                            let mut look = ai.look.take().unwrap();
                            let r = crate::goal::look_call(&mut look, &k, 3, &crate::goal::LookOp::Clear, &mut crate::goal::LiveDraws { rand: &mut || h.rand(), used: 0 });
                            let ai = h.ctl(s).unwrap();
                            ai.look_mode = Some(look.mode as u8);
                            ai.look = Some(look);
                            if let Err(e) = r {
                                ai.refuse(format!("ai::LOOKAT's End: ClearLook(3): {e}"));
                            }
                        }
                        _ => {
                            ai.effects.push(Effect::LookClear);
                            ai.refuse("ai::LOOKAT's End: ClearLook(3) -- the look's words not carried (SetDefaultLookParams' draws)".into());
                        }
                    },
                    Some(_) => {}
                    None => ai.refuse("ai::LOOKAT's End: ClearLook(3): the look mode not known".into()),
                }
            }
        }
        STANCE => {
            // CTStance::End (OVL2 0x5D08A0)
            if let Some(s) = seal
                && rdf(block, 0x10) != 0.0
                && rd32(block, 8) != 2
                && let Some(ai) = h.ctl(s)
            {
                ai.effects.push(Effect::StanceEnd);
            }
        }
        SOUND => {
            // CTSound::End: the instance let finish
            wr32(block, 0xC, 0);
        }
        _ => {}
    }
    Ok(())
}

fn tick2(ty: u16, block: &mut [u8], dt: &mut f32, c: &Consts, h: &mut dyn Host) -> Result<bool, String> {
    let seal = h.arg_seal(rd32(block, 4) as i32);
    match ty {
        GOTO => {
            // CTGoto::Tick (OVL2 0x5DB510)
            need(block, 0x10, "GOTO")?;
            let Some(s) = seal.filter(|&s| h.ctl(s).is_some()) else {
                *dt = 0.0;
                return Ok(true);
            };
            let mut done = rd8(block, 0xE) & 1 != 0;
            if !done {
                let top = h.on_top(s);
                h.ctl(s).unwrap().set_ai_mode(c, 3, top);
                let script = h.in_script(s).ok_or("ai::GOTO: the AI's state (the script's?) not computed")?;
                if script {
                    let b = h.ai_5bc(s).ok_or("ai::GOTO: func_00555890 (the AI's byte 0x5BC) not computed")?;
                    if b == 2 {
                        goto_setup(block, c, s, h)?;
                        script_bit3(h.ctl(s).unwrap(), true);
                    }
                }
                let r = h.path_free(s).ok_or("ai::GOTO: func_005629B0 (the AI's path free) not computed")?;
                done = if rd16(block, 0xC) & 1 != 0 && !c.neg.goto_path_ignored { r } else { true };
            }
            *dt = 0.0;
            Ok(done)
        }
        ANIMATE => {
            // CTPlay::Tick (OVL2 0x5D2F30)
            need(block, 0x30, "ANIMATE")?;
            let Some(d) = dest_seal(block, 0x24, seal, h) else {
                *dt = 0.0;
                return Ok(true);
            };
            let mut done = false;
            match block[0x22] {
                0 => {
                    let t = rdf(block, 0x18) - *dt;
                    wrf(block, 0x18, t);
                    if t <= 0.0 {
                        block[0x22] = 1;
                    }
                }
                1 => {
                    let n = block[0x20] as u32;
                    need(block, 0x30 + 4 * n.max(1) as usize, "ANIMATE")?;
                    let i = if n.wrapping_sub(1) == 0 { 0 } else { (h.rand() % n as i32) as usize };
                    let anim = rd32(block, 0x30 + 4 * i) as i32;
                    if anim != -1 {
                        wr32(block, 0x2C, anim as u32);
                        let cqb = c.cqb.map(|q| q.contains(&anim));
                        if let Some(ai) = h.ctl(d) {
                            ai.effects.push(Effect::PlayAnim { anim, cqb, stance: block[0x21] });
                            match cqb {
                                None => ai.refuse("ai::ANIMATE: the CQB anim types not given (the anim's kind unknown)".into()),
                                Some(true) => ai.refuse("ai::ANIMATE: a CQB anim (bit 6, the victim's death: not run here)".into()),
                                Some(false) => {}
                            }
                        }
                    }
                    block[0x22] = if block[0x23] & 2 != 0 && !c.neg.animate_no_block { 4 } else { 3 };
                }
                3 => {
                    let t = rdf(block, 0x1C) - *dt;
                    wrf(block, 0x1C, t);
                    done = t <= 0.0;
                }
                4 => {
                    let top = h.top_anim(d).ok_or("ai::ANIMATE: the SEAL's top blend not computed")?;
                    // `top ? m_2c == top->m_animType : false`
                    if !(top != -1 && rd32(block, 0x2C) as i32 == top) {
                        block[0x22] = 3;
                    }
                }
                _ => done = true,
            }
            *dt = 0.0;
            Ok(done)
        }
        LOOKAT => {
            // CTLookAt::Tick (OVL2 0x5D73D0)
            need(block, 0x30, "LOOKAT")?;
            let Some(s) = seal else {
                *dt = 0.0;
                return Ok(true);
            };
            let (kind, looking) = (block[0x18] & 0xF, block[0x18] >> 4);
            let w = rd32(block, 0x18);
            let (flags, dir) = (((w >> 8) & 0xFFFF) as u16, (w >> 24) as u8);
            let ent_o = 0x28;
            if looking & 4 != 0 {
                if kind == 2 {
                    let e = ent_get(block, ent_o, h);
                    if e.is_some() {
                        return Err("ai::LOOKAT: an entity's look kept up (SetLookPosW on its target point) not computed".into());
                    }
                }
            } else {
                let mode = h.ctl(s).map(|a| a.look_mode).ok_or("ai::LOOKAT on a SEAL with no AI: its look mode not kept")?;
                // (lane ai12) an awake AI's look mode as PreTick leaves it: its target look is known (the creation's target
                // is never valid record-free: lost, ClearLook(7)), but SensorPreTick's two writers are not -- func_00558640's
                // glance (SetLookDirW(9) / ClearLook(9) on the round robin ai_slice1, whose window every AI's frame moves:
                // the records' `l D 9` lines) and EventTick's SetLookPosW(5) on a heard event (the event pool, sense3)
                let mode = mode.ok_or("ai::LOOKAT: the SEAL's look mode not computed (PreTick's SensorPreTick: func_00558640's glance on ai_slice1 and EventTick's look -- record-only)")?;
                if mode < 4 || c.neg.lookat_mode_ignored {
                    let ok = match kind {
                        // SetLookDirW(AIL_EVENT, dir): AIL_EVENT >= the mode, a unit direction
                        3 => mode <= 3 || c.neg.lookat_mode_ignored,
                        1 | 2 => {
                            let pos = [rdf(block, 0x1C), rdf(block, 0x20), rdf(block, 0x24)];
                            let e = if kind == 2 { ent_get(block, ent_o, h) } else { None };
                            h.look_at(s, kind, pos, e).ok_or("ai::LOOKAT: a point's or an entity's look (SetLookPosW) not computed")?
                        }
                        _ => false,
                    };
                    // (lane aibody16) a direction's look on the carried words: SetLookDirW(AIL_EVENT, dir) (its
                    // SetDefaultLookParams draws from the game's stream), SetLookRate, SetLookFlags, SetLookTimer
                    if ok && kind == 3 && !c.neg.lookat_mode_ignored && c.look.is_some() && h.ctl(s).is_some_and(|a| a.look.is_some()) {
                        let k = c.look.unwrap();
                        let timer = if looking & 1 == 0 { 3.0 } else { rdf(block, 0x10) };
                        let rate = rdf(block, 0x14);
                        use crate::goal::LookOp;
                        let r = (|| -> Result<bool, String> {
                            let ops = [LookOp::DirMap { dir: dir as u32 }, LookOp::Rate(rate), LookOp::Flags(flags as u32), LookOp::Timer(timer)];
                            let mut first = None;
                            for op in ops {
                                if first == Some(false) {
                                    break;
                                }
                                let mut look = h.ctl(s).unwrap().look.take().unwrap();
                                let mut d = crate::goal::LiveDraws { rand: &mut || h.rand(), used: 0 };
                                let r = crate::goal::look_call(&mut look, &k, 3, &op, &mut d);
                                let ai = h.ctl(s).unwrap();
                                ai.look_mode = Some(look.mode as u8);
                                ai.look = Some(look);
                                let r = r?;
                                first.get_or_insert(r);
                            }
                            Ok(first.unwrap_or(false))
                        })();
                        match r {
                            Ok(true) => block[0x18] |= 0x40,
                            Ok(false) => {}
                            Err(e) => h.ctl(s).unwrap().refuse(format!("ai::LOOKAT: SetLookDirW(AIL_EVENT): {e}")),
                        }
                    } else if ok {
                        let timer = if looking & 1 == 0 { 3.0 } else { rdf(block, 0x10) };
                        let rate = rdf(block, 0x14);
                        block[0x18] |= 0x40;
                        let ai = h.ctl(s).unwrap();
                        ai.look_mode = Some(3);
                        // (lane ai28) the look's words this writes are the effect's (not made on the carried words): let go
                        ai.look = None;
                        ai.effects.push(Effect::Look { kind, dir, rate, flags, timer });
                    }
                }
            }
            let r = if block[0x18] & 0x10 != 0 {
                // TaskCountdown: an infinite timer never runs out
                let t = rdf(block, 0x10);
                if t != -1.0 {
                    let t = t - *dt;
                    wrf(block, 0x10, t);
                    t != -1.0 && t <= 0.0
                } else {
                    false
                }
            } else {
                true
            };
            *dt = 0.0;
            Ok(r)
        }
        PARAM => {
            // CTParam::Tick (OVL2 0x5D4510) and its test func_005D4770
            need(block, 0x18, "PARAM")?;
            let mut s = seal;
            if rd16(block, 0x10) != 0 {
                s = ent_seal(block, 0x10, h);
            }
            let has_ai = s.is_some_and(|s| h.ctl(s).is_some());
            let (which, op) = (rd16(block, 8), rd16(block, 0xA));
            let v = rd32(block, 0xC);
            let test = |a: f64, b: f64| match op {
                1 => a != b,
                2 => a == b,
                3 => a > b,
                4 => a < b,
                5 => a >= b,
                6 => a <= b,
                _ => false,
            };
            *dt = 0.0;
            if op == 11 {
                if has_ai {
                    let s = s.unwrap();
                    match which {
                        // SLEEP: SetSleeping
                        5 => {
                            let top = h.on_top(s);
                            h.ctl(s).unwrap().set_sleeping(c, v != 0, top);
                        }
                        8..=10 | 21 => {}
                        // lane aistate: PARAM_COURAGE's func_00570D60(ai, 1, f): unless the courage is the fixed one,
                        // its goal and value both f
                        1 if h.ctl(s).is_some_and(|a| a.courage.is_some()) && c.courage.is_some() => {
                            let ai = h.ctl(s).unwrap();
                            ai.params.insert(which, v);
                            let fixed = c.courage.unwrap().0;
                            let k = ai.courage.as_mut().unwrap();
                            if fixed != k.value {
                                k.goal = f32::from_bits(v);
                                k.value = f32::from_bits(v);
                            }
                        }
                        1..=19 if which != 2 => {
                            let ai = h.ctl(s).unwrap();
                            ai.params.insert(which, v);
                            ai.effects.push(Effect::Param { which, value: v });
                            if matches!(which, 1 | 3 | 6 | 7 | 12 | 16 | 19) {
                                ai.refuse(format!("ai::PARAM {which} set: its setter's own words (not run here)"));
                            }
                        }
                        _ => {}
                    }
                }
                // PARAM_HEALTH set on the SEAL (func_005A5790): the body's
                if which == 2 && s.is_some() {
                    return Err("ai::PARAM: the SEAL's health set (func_005A5790) not computed".into());
                }
                return Ok(true);
            }
            let f = f32::from_bits(v) as f64;
            let i = v as i32 as f64;
            if has_ai && which != 2 && !matches!(which, 9 | 10 | 20 | 22) {
                let ai = h.ctl(s.unwrap()).unwrap();
                // a parameter this side set is tested on its value; else not computed
                let Some(&a) = ai.params.get(&which) else {
                    return Err(format!("ai::PARAM {which} tested: the AI's parameter not computed"));
                };
                return Ok(match which {
                    1 | 3 | 4 | 8 | 12 | 16 => test(f32::from_bits(a) as f64, f),
                    _ => test(a as i32 as f64, i),
                });
            }
            let Some(s) = s else { return Ok(true) };
            match which {
                2 => {
                    let hp = h.health(s).ok_or("ai::PARAM: the SEAL's health not computed")?;
                    Ok(test(hp as f64, f))
                }
                _ => Err(format!("ai::PARAM {which} tested on the SEAL: not computed")),
            }
        }
        SETANIMSET => {
            // CTSetAnimSet::Tick (OVL2 0x5D2370): done at once
            need(block, 0x18, "SETANIMSET")?;
            *dt = 0.0;
            let Some(d) = dest_seal(block, 0x10, seal, h) else { return Ok(true) };
            let flags = rd32(block, 8);
            if flags & 2 != 0 {
                if h.ctl(d).is_some() {
                    // func_005605A0(ai, 1): none in a group; else kind 2 or 3 at even chances (one draw), then the
                    // kind's weapon anim taken unless held (the body's) and the speed asked again
                    let grouped = h.in_group(d).ok_or("ai::SETANIMSET: func_005605A0's InGroup not computed")?;
                    if !grouped {
                        // lane aistate3: kind 1's draw, then func_005605A0(ai, 2 | 3) -- its InGroup asked again (the same)
                        let kind = if h.rand() as f32 * 4.656_613e-10f32 <= 0.5 { 2 } else { 3 };
                        let ai = h.ctl(d).unwrap();
                        ai.effects.push(Effect::WeaponKind(kind));
                        if c.neg.weapon_kind_unrun {
                            ai.refuse("ai::SETANIMSET: func_005605A0 not run (the negative control)".into());
                        } else if let Err(e) = ai.weapon_kind(c, kind, false) {
                            ai.refuse(format!("ai::SETANIMSET: {e}"));
                        } else if let Some(mut k) = h.ctl(d).map(|a| std::mem::take(a)) {
                            // lane aibody6: func_0057D710's GetScript draws, at the call (right after kind's)
                            k.draw_takes(&mut || h.rand());
                            *h.ctl(d).unwrap() = k;
                        }
                    }
                }
            } else if let Some(n) = h.anim_name(rd16(block, 0xC)) {
                if let Some(ai) = h.ctl(d) {
                    ai.effects.push(Effect::AnimSet { set: Some(n), keep: flags & 4 != 0 });
                    ai.animset_moved = true;
                } else {
                    return Err("ai::SETANIMSET on a SEAL with no AI: its anim set not kept".into());
                }
            }
            Ok(true)
        }
        STATE => {
            // CTState::Tick: the stack pushed or popped -- done at once
            need(block, 0x14, "STATE")?;
            *dt = 0.0;
            let mut d = seal;
            if rd16(block, 0xC) != 0 {
                d = ent_seal(block, 0xC, h);
                let _ = ent_seal(block, 0xC, h);
                let _ = ent_seal(block, 0xC, h);
            }
            let Some(d) = d else { return Ok(true) };
            if h.ctl(d).is_none() {
                return Ok(true);
            }
            let (kind, state) = (rd16(block, 0xA), rd16(block, 8));
            // lane aistate3: CTState's kinds (PUSH 0, POPIF 1, POPTO 2, POP 3) -- the push (flags 8) and POPIF written
            let alive = if kind == 0 { h.alive(d) } else { None };
            let master = if kind == 0 && state as i32 == crate::stack::FOLLOW {
                // CEntity::GetEntityList().GetEntity(GetName(0)): the name at 0x2C
                let name: Vec<u8> = block.get(0x2C..).unwrap_or(&[]).iter().take_while(|&&b| b != 0).copied().collect();
                Some(h.entity_by_name(&name).and_then(|e| e.seal))
            } else {
                None
            };
            // the follow's offset in cells: ceil(-z * data_0064FC68), ceil(x * data_0064FC68)
            let cells = [(-rdf(block, 0x28) * c.cell).ceil() as i32, (rdf(block, 0x20) * c.cell).ceil() as i32];
            let ai = h.ctl(d).unwrap();
            ai.effects.push(Effect::State { kind, state });
            if c.neg.state_unrun {
                ai.refuse("ai::STATE not run (the negative control)".into());
                return Ok(true);
            }
            match kind {
                0 => {
                    let bits = h.stance_bits(d);
                    // (lane ai27) func_0054F6E0 for SIGNAL_0's SetAiMode(1): asked only where the state keeps mode 1
                    let top = if state as i32 == crate::stack::RUSH { h.on_top(d) } else { None };
                    let ai = h.ctl(d).unwrap();
                    let pushed = ai.push_state_on(c, state as i32, 8, alive, top) == Some(true);
                    if pushed
                        && let Some(k) = ai.script.as_mut()
                        && let Some(cv) = k.covered.as_mut()
                    {
                        cv.stance = bits.map(|b| b.0);
                        cv.bit2 = bits.and_then(|b| b.1);
                    }
                    if pushed
                        && let Some(m) = master
                    {
                        // func_005FD010 with the entity named a SEAL
                        match m {
                            Some(m) => {
                                ai.follow_master = Some(m);
                                ai.follow_cells = Some(cells);
                                ai.effects.push(Effect::FollowMaster { master: m, cells });
                                // (lane ai8) the pushed follow's own words: OnSignal(SIGNAL_0)'s and CTState's SetOffset(cells)
                                // on the host's follow words when the controller's words are already made
                                if let Err(e) = h.follow_begin(d, cells) {
                                    h.ctl(d).unwrap().refuse(e);
                                }
                            }
                            None => ai.refuse("ai::STATE: a follow pushed without a SEAL named (its master none: not written)".into()),
                        }
                    }
                    if pushed && state as i32 == crate::stack::RUSH {
                        // (lane ai27) CAiSRush::OnSignal(0): SetStance(STAND), then its draws; CTState's words and SetTarget
                        if let Err(e) = rush_push(c, h, d, block) {
                            if let Some(ai) = h.ctl(d) {
                                ai.refuse(e);
                            }
                        }
                    }
                }
                1..=3 => {
                    // lane aigoto2: POPIF -- PopAiState(state): CAiStateStack::Pop(ai, state), only when the top is of the
                    // kind; POPTO -- PopToAiState(state, false): popped until the state is on top, when it is on the stack
                    // (m_10); POP -- PopAiState(): the top
                    let Some(st) = ai.stack.clone() else {
                        ai.refuse("ai::STATE: the AI's state stack not computed".into());
                        return Ok(true);
                    };
                    let n = match kind {
                        1 => st.is(state as i32) as usize,
                        2 if st.m10 & 1u32.wrapping_shl(state as u32) != 0 => st.kinds.iter().take_while(|&&k| k != state as i32).count(),
                        2 => 0,
                        _ => (!st.kinds.is_empty()) as usize,
                    };
                    for _ in 0..n {
                        if let Err(e) = pop_top(c, h, d) {
                            if let Some(ai) = h.ctl(d) {
                                ai.refuse(e);
                            }
                            break;
                        }
                    }
                }
                _ => ai.refuse(format!("ai::STATE: kind {kind} not known")),
            }
            Ok(true)
        }
        PAINT => {
            // CTPaint::Tick (OVL2 0x5D5700): done at once
            need(block, 0x14, "PAINT")?;
            h.paint(rd32(block, 8), rd16(block, 0x10), rd32(block, 0xC), block[0x12])?;
            *dt = 0.0;
            Ok(true)
        }
        STANCE => {
            // CTStance::Tick (OVL2 0x5D0730)
            need(block, 0x18, "STANCE")?;
            if !has_ai(h, seal) {
                *dt = 0.0;
                return Ok(true);
            }
            let t = if c.neg.stance_no_rundown { rdf(block, 0x14) } else { rdf(block, 0x14) - *dt };
            wrf(block, 0x14, t);
            *dt = 0.0;
            Ok(t <= 0.0)
        }
        SOUND => sound_tick(block, dt, seal, h),
        _ => unreachable!(),
    }
}

/// Lane aigoto2: CAiStateStack::Pop (OVL2 0x5F7C40) of the SEAL `d`'s top as the free mission's stacks have it -- the
/// script alone ([`Ctl::pop_script`]), or the follow over the script. The follow's: CAiState::Signal(SIGNAL_1) --
/// func_005F6350(1) (SetDebug(false)), its own stack PopAll'd (empty), func_005F6190 (m_54 -1: nothing), the own part
/// ([`Effect::StackSignal`]`(1)`, ClearGoal, SetAiBit2(false) -- the host's at the restore below), CAiSFollow::OnSignal(1)
/// (the host's follow words: [`Host::follow_end`]; SetFollowMaster(0): the master let go); data_0044D630/628 the
/// follow's kind and result (read only by SIGNAL_3's kind-24 test: not 24); the script under it SIGNAL_3 --
/// func_005F6350(3) ([`Covered`]: the stance through [`Host::stance_restore`], SetAiMode, func_00570F90), the own part
/// (StackSignal(3), ClearGoal), CAiSScript::OnSignal(3): SetAiMode(m_mode_saved), with m_58 its held sequence
/// (m_flags bit 2: refused) else m_held_once, m_60 0 and func_002709B0(m_58, 0) ([`Effect::AnimResume`]), m_bit3's
/// func_005558A0 ([`Effect::RouteGiveBack`], lane aibody11) else func_00555820(ai, 0) (the route's clear: [`Effect::RouteClear`]), m_78's BindAnimSet
/// refused once a set moved; func_005F7470's words.
pub fn pop_top(c: &Consts, h: &mut dyn Host, d: usize) -> Result<(), String> {
    use crate::stack;
    let kinds = h.ctl(d).and_then(|a| a.stack.as_ref()).map(|s| s.kinds.clone()).ok_or("CAiStateStack::Pop: the stack not computed")?;
    match kinds.as_slice() {
        [] => Ok(()),
        [stack::SCRIPT] => {
            h.ctl(d).unwrap().pop_script();
            Ok(())
        }
        [stack::FOLLOW, stack::SCRIPT] => {
            let cov = {
                let ai = h.ctl(d).unwrap();
                let k = ai.script.as_ref().ok_or("CAiStateStack::Pop: the script's words not kept")?;
                if k.f.flags & 4 != 0 {
                    return Err("CAiSScript::OnSignal(3): the held sequence (m_flags bit 2: its stop and resume) not written".into());
                }
                if ai.animset_moved {
                    ai.effects.push(Effect::ScriptSetBack);
                }
                k.covered.ok_or("func_005F6350(3): the covered state's saves not kept")?
            };
            let (stance, bit2) = match (cov.stance, cov.bit2) {
                (Some(s), Some(b)) => (s, b),
                _ => return Err("func_005F6350(3): the stance and bit 2 saved not known (the host's stance words at the push)".into()),
            };
            // SIGNAL_1 to the follow
            {
                let ai = h.ctl(d).unwrap();
                ai.debug = false;
                ai.effects.push(Effect::StackSignal(1));
                ai.own_signal_goal(1);
            }
            h.follow_end(d).ok_or("CAiSFollow::OnSignal(1): the follow's words not on the host")??;
            {
                let ai = h.ctl(d).unwrap();
                ai.follow_master = None;
                ai.follow_cells = None;
                if let Some(st) = ai.stack.as_mut() {
                    st.kinds.remove(0);
                }
            }
            // SIGNAL_3 to the script: func_005F6350(3)
            h.stance_restore(d, stance, bit2).ok_or("func_005F6350(3): SetStanceDelayed on the host's stance words")??;
            // SetAiMode's func_0054F6E0 (the SEAL on top of another), asked once: the two SetAiMode calls are back to back
            let top = h.on_top(d);
            let ai = h.ctl(d).unwrap();
            ai.set_ai_mode(c, cov.mode, top);
            if !ai.speed_factor(c, cov.speed) {
                return Err("func_00570F90: data_0066AD00 / data_00650020 not read".into());
            }
            ai.effects.push(Effect::StackSignal(3));
            ai.own_signal_goal(3);
            let k = ai.script.as_mut().unwrap();
            let bit3 = k.bit3;
            let saved = k.mode_saved.take().ok_or("CAiSScript::OnSignal(3): m_mode_saved not kept")?;
            k.covered = None;
            let anim = k.anim;
            if anim.is_some() {
                k.f.w.held_once = true;
                k.f.w.m60 = 0.0;
            }
            ai.set_ai_mode(c, saved, top);
            if let Some(a) = anim {
                ai.effects.push(Effect::AnimResume(a));
            }
            ai.effects.push(if bit3 { Effect::RouteGiveBack } else { Effect::RouteClear(false) });
            if let Some(st) = ai.stack.as_mut() {
                st.update(false);
            }
            match &ai.refused {
                Some(e) => Err(e.clone()),
                None => Ok(()),
            }
        }
        k => Err(format!("CAiStateStack::Pop: the stack {k:?} (only the script, or the follow over it, written)")),
    }
}

/// CTSound::Tick: the sound picked (a draw over the "name" items), played at the SEAL -- or the named entity's --
/// once; a blocking one waits for its instance. (lane n50) That wait is ONE tick on the port: its silent sound
/// server answers a play command's handle 0 before the next tick (`client::jukebox`'s IsPlaying), and with no
/// instance at all (the alertness above the task's, no such sound) `!m_started && m_blocking && m_inst` is false
/// -- either way the second tick is done. (cb-shoot-5's Roadwatch1_start: its blocking ^M51_117 at 1699, the HOLD
/// after it drawn at 1701; refused before, the script stalled for the rest of the record.)
fn sound_tick(block: &mut [u8], dt: &mut f32, seal: Option<usize>, h: &mut dyn Host) -> Result<bool, String> {
    need(block, 0x10, "SOUND")?;
    let w = rd32(block, 8);
    let (blocking, aware_max, started) = (w & 1 != 0, (w >> 3) & 0xF, w & 0x100 != 0);
    let (count, items, event) = ((w >> 9) & 0xFF, (w >> 17) & 0xFF, w >> 25);
    let mut done = true;
    if started {
        let names: Vec<&[u8]> = block[0x10..].split(|&b| b == 0).collect();
        let n = items.wrapping_sub(1);
        let pick = if n == 0 { 1 } else { (h.rand() % (n as i32 + 1)) as u32 + 1 };
        // GetName(pick): 0 past the last
        let Some(name) = (pick <= count).then(|| names.get(pick as usize)).flatten().map(|n| n.to_vec()) else {
            *dt = 0.0;
            return Ok(true);
        };
        let ent = names.first().map(|n| n.to_vec()).unwrap_or_default();
        let mut who = seal;
        if !ent.is_empty() {
            who = h.entity_by_name(&ent).and_then(|e| e.seal);
        }
        let alive = match who {
            Some(s) => h.alive(s).ok_or("ai::SOUND: the SEAL alive not computed")?,
            None => false,
        };
        let old = std::env::var_os("N50_NO_SND_BLOCK").is_some();
        if let (Some(s), true) = (who, alive) {
            let plays = if h.ctl(s).is_some() { h.aware(s).map(|a| a <= aware_max as i32) } else { Some(true) };
            if blocking && old {
                return Err("ai::SOUND blocking: the sound instance (CSndInstance) not kept here".into());
            }
            if plays != Some(false) {
                let flat = w & 4 != 0 || h.player_seal() == Some(s);
                h.sound_play(Some(s), &name, w & 2 != 0, flat, plays.is_none().then_some(aware_max as u8));
            }
            if let Some(ai) = h.ctl(s) {
                ai.effects.push(Effect::Sound { name, plays });
                if event != 0 && plays != Some(false) {
                    ai.refuse("ai::SOUND's event: func_0055FEE0 (the voice event: not run here)".into());
                }
            }
        } else if ent.is_empty() && w & 4 != 0 && blocking && old && who.is_none() {
            return Err("ai::SOUND blocking: the sound instance (CSndInstance) not kept here".into());
        } else if ent.is_empty() && w & 4 != 0 && (!old || who.is_none()) {
            // the game's `else if (!ent || !*ent)`: no SEAL, or the task's own SEAL dead -- a broadcast played flat
            h.sound_play(None, &name, w & 2 != 0, true, None);
        }
        wr32(block, 8, rd32(block, 8) & !0x100);
        if blocking {
            done = false;
        }
    }
    *dt = 0.0;
    Ok(done)
}

#[cfg(test)]
mod ai6_tests {
    use super::*;

    fn consts() -> Consts {
        Consts { glance: 0.0, cqb: None, look: None, neg: Neg::default(), script_waits: Some([0.0, 1.0, 1.0, 1.0, 1.0]), courage: Some((42.0, -0.2)), flee: None, under: Some((crate::shotat::UnderK { amount: 2.5, courage_k: 0.9, courage_fixed: 42.0, rate: -0.15 }, 1.5, 2.0)), difficulty_table: None, difficulty: 1, kinds: None, speed_lo: None, cell: 0.1 }
    }

    #[test]
    fn sleep_signals() {
        let c = consts();
        // a Navy SEAL following: SetSleeping(true) signals 5 into the follow (no case of its own)
        let mut f = Ctl { stack: Some(Ctl::created_stack(true)), ..Default::default() };
        f.set_sleeping(&c, true, Some(false));
        assert!(f.refused.is_none() && f.asleep && !f.entity_on);
        assert_eq!(f.effects, vec![Effect::StackSignal(5)]);
        // a suspended SEAL woken: the node shut again
        let mut s = Ctl { stack: Some(crate::stack::Stack { kinds: vec![18, 9], ..Default::default() }), asleep: true, ..Default::default() };
        s.set_sleeping(&c, false, Some(false));
        assert!(s.refused.is_none(), "{:?}", s.refused);
        assert_eq!(s.effects, vec![Effect::StackSignal(6), Effect::NodeActive(false)]);
        // a script on top without its words: refused
        let mut k = Ctl { stack: Some(Ctl::created_stack(false)), ..Default::default() };
        k.set_sleeping(&c, true, Some(false));
        assert!(k.refused.as_deref().is_some_and(|r| r.contains("OnSignal(5)")));
        // lane ai7: the script pushed by ActivateEx: its band's sequence (m_mode 255: on_awareX) paused and resumed
        let mut k = Ctl::default();
        k.push_script(Some(7));
        k.set_sleeping(&c, true, Some(false));
        k.set_sleeping(&c, false, Some(false));
        assert!(k.refused.is_none(), "{:?}", k.refused);
        let seq = |op| Effect::Seq { anim: 7, op, name: "on_awareX".into() };
        assert_eq!(k.effects, vec![Effect::StackSignal(5), seq(SeqOp::Pause), Effect::StackSignal(6), seq(SeqOp::Resume)]);
    }

    #[test]
    fn script_tick() {
        let c = consts();
        let mut k = Ctl::default();
        k.push_script(Some(3));
        let yes = |_: &str| true;
        let mut i = ScriptIn { running: Some(true), aware: None, exists: &yes, dt: 0.5 };
        // held once: cleared, the band not read
        assert_eq!(k.script_tick(&c, &i), Some(true));
        assert!(k.refused.is_none() && !k.script.as_ref().unwrap().f.w.held_once);
        // the band 0 after 0.1 s: m_mode 255 -> 0, on_awareX stopped, on_aware0 activated, the route cleared
        i.aware = Some((0, 0.1));
        assert_eq!(k.script_tick(&c, &i), Some(true));
        let w = k.script.as_ref().unwrap().f.w;
        assert_eq!((w.mode, w.seq, w.m60), (0, 0, 0.0));
        let seq = |op, n: &str| Effect::Seq { anim: 3, op, name: n.into() };
        assert_eq!(k.effects, vec![seq(SeqOp::Stop, "on_awareX"), seq(SeqOp::Activate, "on_aware0"), Effect::RouteClear(false)]);
        // the same band: m_60 runs on
        assert_eq!(k.script_tick(&c, &i), Some(true));
        assert_eq!(k.script.as_ref().unwrap().f.w.m60, 0.5);
        // the band unknown: refused
        i.aware = None;
        assert_eq!(k.script_tick(&c, &i), None);
        assert!(k.refused.as_deref().is_some_and(|r| r.contains("GetAiAware")));
    }

    #[test]
    fn script_signals_and_pop() {
        let c = consts();
        let yes = |_: &str| true;
        let i = ScriptIn { running: Some(true), aware: Some((0, 0.0)), exists: &yes, dt: 0.1 };
        // 2 on its own anim holds, 3 lets go (m_5f 255); another anim's touches nothing
        let mut k = Ctl::default();
        k.push_script(Some(3));
        k.script.as_mut().unwrap().f.w.m5f = 1;
        k.anim_signal(Some(4), 2);
        assert!(!k.script.as_ref().unwrap().f.w.hold);
        k.anim_signal(Some(3), 2);
        assert!(k.script.as_ref().unwrap().f.w.hold && k.script.as_ref().unwrap().f.w.m5f == 255);
        k.anim_signal(Some(3), 3);
        assert!(!k.script.as_ref().unwrap().f.w.hold);
        // 1 ends it: m_58 cleared, the next Tick done and the script popped (the empty stack's words)
        k.anim_signal(Some(3), 1);
        assert_eq!(k.script.as_ref().unwrap().anim, None);
        assert_eq!(k.script_tick(&c, &i), Some(false));
        assert!(k.refused.is_none() && k.script.is_none());
        assert_eq!(k.stack, Some(crate::stack::Stack::default()));
        assert_eq!(k.effects.last(), Some(&Effect::StackSignal(1)));
        // an empty stack takes signals; SUSPENDED's push refuses
        k.anim_signal(Some(3), 1);
        assert!(k.refused.is_none());
        k.anim_signal(Some(3), 4);
        assert!(k.refused.is_some());
        // a stopped anim pops too; a moved anim set refuses the rebind
        let mut k = Ctl::default();
        k.push_script(Some(3));
        k.animset_moved = true;
        let stopped = ScriptIn { running: Some(false), ..i };
        assert_eq!(k.script_tick(&c, &stopped), Some(false));
        assert!(k.refused.as_deref().is_some_and(|r| r.contains("BindAnimSet")));
    }

    #[test]
    fn aware_tick_and_courage() {
        let c = consts();
        let mut k = Ctl::default();
        let who = crate::aware::Who { asleep15: false, alive: true };
        assert!(k.aware_tick(&c, who, false, 0.1).is_err());
        let p = gamez::chars::AiParams { aware_decay: -0.25, courage: 0.3, ..Default::default() };
        k.init_params(&c, p);
        assert_eq!(k.courage.unwrap().value, 0.3);
        k.aware.decay = crate::aware::Decay { value: 0.7, goal: 0.4, exponential: false };
        // (lane aistate3) the alert valve at the band the value is in (a band change refuses: func_005604C0/D0 unwritten)
        k.alert_band = 3;
        k.aware_tick(&c, who, false, 0.1).unwrap();
        assert_eq!(k.aware.decay.value, 0.7 + 0.025 * (0.4 - 0.7));
        assert_eq!(k.aware_band(), (3, 0.1));
        // (lane aigoto) a band change: 2 -> 3 is func_005604D0(5) -- the ready kind taken, the bored kind the body held
        // kept in m_weapon_kind; back to band 0, func_005604C0 restores it
        let mut c = c;
        c.kinds = Some([0, 4, 4, 5, 3, 1, 2]);
        c.speed_lo = Some(0.0);
        k.group = Some(false);
        k.weapon = 4;
        k.alert_band = 2;
        k.aware_tick(&c, who, false, 0.1).unwrap();
        assert_eq!((k.alert_band, k.weapon, k.weapon_kind_kept), (3, 1, Some(1)));
        k.aware.decay = crate::aware::Decay { value: 0.0, goal: 0.0, exponential: false };
        // kind 1 kept: its 2-or-3 draw is the body's Tick's (lane n50 WIP 13: `Effect::TickKind1`, `Ctl::kind1_drawn`)
        k.effects.clear();
        k.aware_tick(&c, who, false, 0.1).unwrap();
        assert_eq!(k.alert_band, 0);
        assert!(matches!(k.effects.last(), Some(Effect::TickKind1)));
        k.alert_band = 3;
        k.weapon_kind_kept = Some(4);
        k.aware_tick(&c, who, false, 0.1).unwrap();
        assert_eq!((k.alert_band, k.weapon), (0, 3));
    }

    /// Lane aibody11: func_00572240 on the controller (m_underfire, m_724/m_730, ScaleRange, the group's Abort refused)
    /// and CSealCtrlAi::Tick's under-fire part: DecayTick(-0.15) below data_0064FDE8, the SHOTAT push refused past it.
    #[test]
    fn under_fire_take_and_tick() {
        let c = consts();
        let who = crate::aware::Who { asleep15: false, alive: true };
        let mut k = Ctl { group: None, ..Default::default() };
        k.init_params(&c, gamez::chars::AiParams { aware_decay: -0.25, courage: 0.3, ..Default::default() });
        assert!(k.take_alert(&c, 2, [1.0, 2.0, 3.0], 1.0).is_err_and(|e| e.contains("InGroup")));
        let mut k = Ctl { group: Some(false), ..Default::default() };
        k.init_params(&c, gamez::chars::AiParams { aware_decay: -0.25, courage: 0.3, ..Default::default() });
        k.take_alert(&c, 2, [1.0, 2.0, 3.0], 1.0).unwrap();
        assert_eq!((k.underfire.value, k.m724, k.m730, k.courage.unwrap().value), (1.0, [1.0, 2.0, 3.0], Some(2), 0.3 * 0.9));
        k.aware_tick(&c, who, false, 0.1).unwrap();
        assert_eq!(k.underfire.value, 1.0 + 0.015 * (0.0 - 1.0));
        k.take_alert(&c, 2, [1.0, 2.0, 3.0], 0.0).unwrap();
        assert!(k.aware_tick(&c, who, false, 0.1).is_err_and(|e| e.contains("SHOTAT")));
    }

    /// Lane aigoto2: a host of one AI SEAL with stance words (m_stance, m_stance_asked, m_aibit2) and a stream.
    struct PopHost {
        k: Ctl,
        stance: (i32, i32, Option<bool>),
        draws: usize,
        ended: usize,
    }
    impl Host for PopHost {
        fn arg_seal(&mut self, _: i32) -> Option<usize> {
            None
        }
        fn anim_name(&self, _: u16) -> Option<Vec<u8>> {
            None
        }
        fn anim(&self) -> String {
            String::new()
        }
        fn entity_by_name(&self, _: &[u8]) -> Option<Ent> {
            None
        }
        fn entity_by_id(&self, _: u32) -> Option<Ent> {
            None
        }
        fn seal_count(&self) -> usize {
            1
        }
        fn seal_team(&self, _: usize) -> u32 {
            0
        }
        fn ctl(&mut self, _: usize) -> Option<&mut Ctl> {
            Some(&mut self.k)
        }
        fn rand(&mut self) -> i32 {
            self.draws += 1;
            0x4000_0000
        }
        fn stance_bits(&mut self, _: usize) -> Option<(i32, Option<bool>)> {
            Some((self.stance.0, self.stance.2))
        }
        fn on_top(&mut self, _: usize) -> Option<bool> {
            Some(false)
        }
        fn follow_end(&mut self, _: usize) -> Option<Result<(), String>> {
            self.ended += 1;
            Some(Ok(()))
        }
        fn stance_restore(&mut self, _: usize, stance: i32, bit2: bool) -> Option<Result<(), String>> {
            if stance != self.stance.1 {
                self.rand();
                self.stance.1 = stance;
            }
            self.stance.2 = Some(bit2);
            Some(Ok(()))
        }
    }

    /// Lane aigoto2: the follow popped off the script, as rec25a's seal 7 (line 305278: the follow's pop; its push at
    /// 67203): before the push mode 1 (from 0), stance 0 asked 0, bits 381030 (m_aibit2 clear); after the pop mode 1
    /// from 6, stance 0 asked 0 (no draw), bits 381030 again (bit 2, set while following, given back clear), the stack
    /// [1] (m_c 3ffffbd6, m_10 2).
    #[test]
    fn follow_popped_off_the_script() {
        let mut c = consts();
        c.kinds = Some([0, 4, 4, 5, 3, 1, 2]);
        c.speed_lo = Some(0.0);
        let mut k = Ctl::default();
        k.push_script(Some(7));
        assert_eq!(k.weapon_kind(&c, 3, false), Ok(true));
        let (mode, speed) = (k.mode, k.speed);
        let mut h = PopHost { k, stance: (0, 0, Some(false)), draws: 0, ended: 0 };
        let cov = Covered { stance: Some(0), bit2: Some(false), mode, speed };
        assert_eq!(h.k.push_state(&c, crate::stack::FOLLOW, 8, Some(true)), Some(true));
        let sc = h.k.script.as_mut().unwrap();
        assert_eq!(sc.covered.map(|v| (v.mode, v.speed)), Some((1, speed)));
        assert_eq!(sc.mode_saved, Some(1));
        sc.covered.as_mut().unwrap().stance = Some(0);
        sc.covered.as_mut().unwrap().bit2 = Some(false);
        assert_eq!(sc.covered, Some(cov));
        h.k.follow_master = Some(3);
        h.stance.2 = Some(true);
        assert_eq!(pop_top(&c, &mut h, 0), Ok(()));
        let st = h.k.stack.clone().unwrap();
        assert_eq!((st.kinds, st.c, st.m10), (vec![1], 0x3FFF_FBD6, 2));
        assert_eq!((h.k.mode, h.k.mode_prev), (1, 6));
        assert_eq!((h.stance, h.draws, h.ended), ((0, 0, Some(false)), 0, 1));
        assert_eq!(h.k.follow_master, None);
        assert!(h.k.effects.contains(&Effect::AnimResume(7)));
        assert!(h.k.refused.is_none());
        // a different stance saved than asked: SetStanceDelayed draws
        let mut k = Ctl::default();
        k.push_script(Some(7));
        let mut h = PopHost { k, stance: (1, 1, Some(false)), draws: 0, ended: 0 };
        assert_eq!(h.k.push_state(&c, crate::stack::FOLLOW, 8, Some(true)), Some(true));
        let cv = h.k.script.as_mut().unwrap().covered.as_mut().unwrap();
        cv.stance = Some(0);
        cv.bit2 = Some(false);
        assert_eq!(pop_top(&c, &mut h, 0), Ok(()));
        assert_eq!((h.stance.1, h.draws), (0, 1));
        // the saves not known: refused
        let mut k = Ctl::default();
        k.push_script(Some(7));
        let mut h = PopHost { k, stance: (0, 0, Some(false)), draws: 0, ended: 0 };
        h.k.push_state(&c, crate::stack::FOLLOW, 8, Some(true));
        assert!(pop_top(&c, &mut h, 0).is_err());
    }

    #[test]
    fn weapon_kind_and_follow_push() {
        let mut c = consts();
        c.kinds = Some([0, 4, 4, 5, 3, 1, 2]);
        c.speed_lo = Some(0.0);
        let mut k = Ctl::default();
        // func_005605A0(ai, 2): bored02's kind taken, the speed 0.12 (func_005609F0(ai, 1))
        assert_eq!(k.weapon_kind(&c, 2, false), Ok(true));
        assert_eq!((k.weapon, k.speed, k.m_768), (4, f32::from_bits(0x3DF5_C28F), 1.0));
        assert_eq!(k.effects, vec![Effect::TakeWeapon(4, None)]);
        // the kind held: nothing; in a group (not kind 6): nothing
        assert_eq!(k.weapon_kind(&c, 2, false), Ok(false));
        assert_eq!(k.weapon_kind(&c, 5, true), Ok(false));
        // ready (kind 5): taken, the speed m_768 again
        assert_eq!(k.weapon_kind(&c, 5, false), Ok(true));
        assert_eq!((k.weapon, k.speed), (1, 1.0));
        // the follow pushed over the script: its anim paused, mode 6 (from 1), the speed asked at 1.0
        let mut k = Ctl::default();
        k.push_script(Some(7));
        assert_eq!(k.weapon_kind(&c, 3, false), Ok(true));
        assert_eq!(k.push_state(&c, crate::stack::FOLLOW, 8, Some(true)), Some(true));
        let st = k.stack.clone().unwrap();
        assert_eq!((st.kinds, st.c, st.m10), (vec![9, 1], 0x1FFF_F9D6, 0x202));
        assert_eq!((k.mode, k.mode_prev, k.speed), (6, 1, f32::from_bits(0x3DF5_C28F)));
        assert!(k.effects.contains(&Effect::AnimPause(7)));
        // again: the top's own kind (no flag 1) -- not pushed
        assert_eq!(k.push_state(&c, crate::stack::FOLLOW, 8, Some(true)), Some(false));
        // dead: not pushed; alive unknown: refused
        let mut k = Ctl::default();
        k.push_script(None);
        assert_eq!(k.push_state(&c, crate::stack::FOLLOW, 8, Some(false)), Some(false));
        assert_eq!(k.push_state(&c, crate::stack::FOLLOW, 8, None), None);
    }
}
