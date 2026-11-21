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

/// A command's name by id (`None`: not the ai set's).
pub fn name(ty: u16) -> Option<&'static str> {
    (ty >> 8 == 2 && ty & 0xFF != 0).then(|| NAMES.get((ty & 0xFF) as usize - 1).copied()).flatten()
}

/// The commands this module runs (Begin/Tick/End as the decomp's).
pub fn runs(ty: u16) -> bool {
    matches!(ty, COMM | DEBUG | HOLD | INSTATE | SETMODE | SIGNAL)
}

/// The constant the commands read from OVL2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Consts {
    /// data_00650098: the mode 1 glance's start (SetAiMode(1)'s m_3fc)
    pub glance: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let b = zsealetc.at(0x0065_0098, 4)?;
        Some(Consts { glance: f32::from_le_bytes(b.try_into().ok()?) })
    }
}

/// What a command asked of the SEAL's AI that this side records rather than runs (the AI's own tick consumes
/// them; each one refuses the controller until something runs it).
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CAiState::Signal(&m_stateStack, sig) (SetSleeping's 5 and 6)
    StackSignal(i32),
    /// CSealCtrlAi::AnimSignal(the running anim, signal) (ai::SIGNAL)
    AnimSignal { anim: String, signal: i32 },
    /// CSealUnit::GetUnitByTeam(team)->IssueCommand(seal, cmd) (ai::COMM)
    Command { team: u32, cmd: u16 },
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
    /// the effects queued for the AI's own tick
    pub effects: Vec<Effect>,
    /// the first thing asked of this controller that this side does not compute: from then on its words
    /// are not the game's
    pub refused: Option<String>,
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
            effects: Vec::new(),
            refused: None,
        }
    }
}

impl Ctl {
    fn refuse(&mut self, why: String) {
        self.refused.get_or_insert(why);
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
            6 | 2 => self.throttles_rest = Some(true),
            3 => return self.refuse("SetAiMode(3): func_0056C080, the path's deploy".into()),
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

    fn signal(&mut self, sig: i32) {
        // CAiState::Signal over an empty stack does nothing
        match &self.stack {
            Some(s) if s.kinds.is_empty() => {}
            Some(_) => {
                self.effects.push(Effect::StackSignal(sig));
                self.refuse(format!("CAiState::Signal({sig}) into the states (not run here)"));
            }
            None => self.refuse(format!("CAiState::Signal({sig}): the state stack is not computed")),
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
}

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

/// TASK_ENT::Get at `o` in the block (writing its type and id back as the game does).
fn ent_get(b: &mut [u8], o: usize, h: &mut dyn Host) -> Option<Ent> {
    match rd16(b, o) {
        1 => {
            let n = h.anim_name(rd16(b, o + 2)).and_then(|n| h.entity_by_name(&n));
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
    let seal = h.arg_seal(rd32(block, 4) as i32);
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
                    if (!ai.has_respawned && flags & 0x20000 == 0) || flags & 0x10000 != 0 {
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
                // the unit's IssueCommand: the team's AI controllers take it (not run here)
                for s in 0..h.seal_count() {
                    if (1u32.wrapping_shl(team)) & h.seal_team(s) != 0
                        && let Some(ai) = h.ctl(s)
                    {
                        ai.effects.push(Effect::Command { team, cmd });
                        ai.refuse(format!("CSealUnit::IssueCommand({cmd}) (the unit's command: not run here)"));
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
                let ai = h.ctl(dest.unwrap()).unwrap();
                ai.effects.push(Effect::AnimSignal { anim, signal: rd32(block, 8) as i32 });
                ai.refuse("CSealCtrlAi::AnimSignal (into the states: not run here)".into());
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
            if !done {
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
                    Ok(if whole { st.m10 & 1u32.wrapping_shl(state as u32) != 0 } else { st.is(state) })
                }
                None if remote => Err("ai::INSTATE: a remote SEAL's network state".into()),
                None => Ok(false),
            }
        }
        _ => Err(format!("ai::{}: not run here", name(ty).unwrap_or("?"))),
    }
}
