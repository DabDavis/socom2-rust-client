//! Lane S15: the AI's state stack -- `CAiStateStack` (ai/seal_aistate.cpp: Push 0x5F7EE0, Set 0x5F7D80,
//! Pop 0x5F7C40, Pop(kind) 0x5F7990, PopTo 0x5F7B10 / 0x5F7A40, PopAll 0x5F7920), the words its update
//! keeps (`func_005F7470`: m_c the kinds that may be pushed -- every state's mask ANDed, 0x100 under a
//! group with cameras --, m_10 the kinds on it, m_14's held-script bit) and `CSealCtrlAi::CanPushAiState`
//! (0x5F5CD0) -- held to socom-port lane S15's `[ai] <id> P` lines (every op, with the words after it and
//! the stack it was on: the controller's own or a state's) and `[ai] <id> Q` lines (every CanPushAiState,
//! with what it decides from).
//!
//! A pop's nested work is its own lines: a state left (signal 1) empties its own stack first (PopAll on
//! it, `sub 1`), Pop(kind) / PopTo / PopAll print after the pops they make. So [`Stacks::apply`] makes
//! one op's own change -- a push or set puts one state on, a pop takes one off -- and the wrappers
//! (`~`, `>`, `)`, `*`) only update the words; whether the stack then holds what the line says is the
//! check. States' stacks nest (a target state's plan has a stack of its own): a `sub` line's stack is
//! found down the running chain (the top state's own, its top's own, ...).
//!
//! What CanPushAiState asks that is not the stack's: the controller's bits 8 and 9 (`b`), the SEAL alive,
//! the stun anim (`stun`), the group's camera bit; and the top state's own CanPushAiState -- written for
//! the states without one (true), the deploy (false), the vehicle (true) and the script (its kinds 12 and
//! 26 only when not held and in its own mode half a second on: `sc`); the action's, the breach's, the
//! surrender's and the hostage's read their own steps (not traced): the record's `own`. m_14's bit 2 (a
//! held script on the stack, kept by func_005F7470 as the stack or a state's flags change) is the Q
//! line's.
use crate::record::hexf;

/// `StatePushMask` (seal_aistate.cpp's inline): the kinds a state of a kind lets be pushed on it.
pub const fn push_mask(kind: i32) -> u32 {
    match kind {
        0 => 0x3FFF_FFFE,
        1 => 0x3FFF_FBD6,
        2 => 0x3FFF_FFFA,
        3 => 0x0104_48C2,
        4 => 0x1905_4BC6,
        5 => 0x1904_4AC6,
        6 => 0x1987_4A8E,
        7 => 0x188D_0040,
        8 => 0x3FFF_FEFE,
        9 => 0x1FFF_FDFE,
        10 => 0x0FFF_FBFE,
        11 => 0x1FFF_F7FE,
        12 => 0x3BFF_E8F6,
        13 => 0x17FF_DFFE,
        14 => 0x1104_0000,
        15 => 0x1904_49C6,
        16 => 0x1FFE_48C6,
        17 => 0x190C_48C6,
        18 => 0x0100_0000,
        19 => 0x3104_0800,
        20 | 21 | 26 => 0x3904_48C2,
        22 => 0x3905_49C2,
        23 => 0x190F_4BC0,
        24 => 0x0004_0000,
        25 => 0x399C_4942,
        27 => 0x3104_68C2,
        28 => 0x2104_2000,
        29 => 0x1BFD_E9DA,
        _ => 0,
    }
}

pub const SCRIPT: i32 = 1;
pub const HOLD: i32 = 2;
/// (lane n47) AI_STATE_AVOID
pub const AVOID: i32 = 3;
pub const DEPLOY: i32 = 4;
pub const SURRENDER: i32 = 6;
pub const USEVEHICLE: i32 = 7;
pub const GOTO: i32 = 8;
pub const FOLLOW: i32 = 9;
pub const BREACH: i32 = 10;
pub const ACTION: i32 = 11;
pub const PURSUE: i32 = 12;
pub const ANIMATE: i32 = 13;
pub const CQBATTACK: i32 = 14;
pub const PATHRECOVER: i32 = 16;
pub const SUSPENDED: i32 = 18;
pub const SHOTAT: i32 = 19;
pub const RELOAD: i32 = 20;
pub const NOAMMO: i32 = 21;
pub const HOSTAGE: i32 = 23;
pub const TARGET: i32 = 26;
pub const STUNRESPONSE: i32 = 28;
pub const RUSH: i32 = 29;

/// One stack: its kinds, the top first, and the two words func_005F7470 computes from them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub kinds: Vec<i32>,
    /// m_c: the kinds that may be pushed (-1 when new)
    pub c: u32,
    /// m_10: the kinds on the stack, a bit each
    pub m10: u32,
}

impl Default for Stack {
    fn default() -> Self {
        Stack {
            kinds: Vec::new(),
            c: u32::MAX,
            m10: 0,
        }
    }
}

impl Stack {
    /// func_005F7470's two words, from the bottom state up: every state's mask ANDed into m_c (a group
    /// with cameras leaves 0x100: the target state only), its kind's bit into m_10.
    pub fn update(&mut self, group_cams: bool) {
        self.c = u32::MAX;
        self.m10 = 0;
        for &k in self.kinds.iter().rev() {
            self.c &= push_mask(k);
            self.m10 |= 1u32.wrapping_shl(k as u32);
        }
        if group_cams {
            self.c = 0x100;
        }
    }

    pub fn top(&self) -> i32 {
        self.kinds.first().copied().unwrap_or(0)
    }

    /// `Is(kind)`: not empty and the top of that kind
    pub fn is(&self, kind: i32) -> bool {
        self.kinds.first() == Some(&kind)
    }
}

/// A stack and its states' own stacks (`subs[i]` is `kinds[i]`'s, the top first) -- a state's stack holds
/// states with stacks of their own (a target state's plan).
#[derive(Clone, Debug, Default)]
pub struct Level {
    pub st: Stack,
    pub subs: Vec<Level>,
}

/// A controller's stacks: its own and, below each state, the state's own.
#[derive(Clone, Debug, Default)]
pub struct Stacks {
    pub main: Level,
    /// the group's camera bit as the controller's ops saw it (the Q line's `grp`; none seen: false)
    pub group_cams: bool,
}

/// One `[ai] <id> P` line.
#[derive(Clone, Debug, PartialEq)]
pub struct POp {
    pub op: char,
    pub kind: i32,
    pub arg: u32,
    /// m_c, m_10, m_14 of the stack operated on, after the op
    pub words: Option<[u32; 3]>,
    /// a state's own stack (its size and kinds after the op, the top first), not the controller's
    pub sub: Option<Vec<i32>>,
    /// the controller's stack after the op, the top first
    pub stack: Vec<i32>,
}

pub fn parse_p(t: &[&str]) -> Option<POp> {
    // P <op> <kind> <arg> r <answer> [cw <c> <m10> <m14> sub <0|1> [<n> <kinds>]] n <size> s <kinds>
    let op = t.first()?.chars().next()?;
    let kind = t.get(1)?.parse().ok()?;
    let arg = t.get(2)?.parse().ok()?;
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let mut words = None;
    let mut sub = None;
    if let Some(i) = t.iter().position(|x| *x == "cw") {
        words = Some([hex(t.get(i + 1)?)?, hex(t.get(i + 2)?)?, hex(t.get(i + 3)?)?]);
        if t.get(i + 4) == Some(&"sub") && t.get(i + 5) == Some(&"1") {
            let n: usize = t.get(i + 6)?.parse().ok()?;
            sub = Some((0..n).map(|k| t.get(i + 7 + k).and_then(|x| x.parse().ok())).collect::<Option<Vec<i32>>>()?);
        }
    }
    let ni = t.iter().position(|x| *x == "n")?;
    let n: usize = t.get(ni + 1)?.parse().ok()?;
    let stack = (0..n).map(|k| t.get(ni + 3 + k).and_then(|x| x.parse().ok())).collect::<Option<Vec<i32>>>()?;
    Some(POp {
        op,
        kind,
        arg,
        words,
        sub,
        stack,
    })
}

impl Stacks {
    /// The states' stacks down the running chain, the deepest first: the top state's own, its top's own, ...
    /// (index 0 the deepest state's own -- always empty --, the last the main top's own). As paths of
    /// indices from the main level (every step through `subs[0]`).
    fn chain_depth(&self) -> usize {
        let mut d = 0;
        let mut l = &self.main;
        while !l.st.kinds.is_empty() {
            l = &l.subs[0];
            d += 1;
        }
        d
    }

    fn level_at(&mut self, depth: usize) -> &mut Level {
        let mut l = &mut self.main;
        for _ in 0..depth {
            l = &mut l.subs[0];
        }
        l
    }

    pub fn main_stack(&self) -> &Stack {
        &self.main.st
    }

    /// One P line's op on the stack it names; the words brought up to date. A state's own stack (`sub`) is
    /// found down the running chain: a push goes on the deepest state's own, a pop or a set comes off the
    /// stack the deepest state is on, a wrapper's stack is the deepest whose kinds are the line's. Err when
    /// the op cannot be made. Returns the stack operated on, after.
    pub fn apply(&mut self, p: &POp) -> Result<Stack, &'static str> {
        let cams = self.group_cams;
        let deepest = self.chain_depth();
        let depth = match &p.sub {
            None => 0,
            Some(kinds) => match p.op {
                '+' => deepest,
                '-' | '=' => {
                    if deepest < 2 {
                        return Err("a state's stack with no state on it");
                    }
                    deepest - 1
                }
                _ => {
                    let mut d = None;
                    for k in (1..=deepest).rev() {
                        if self.level_at(k).st.kinds == *kinds {
                            d = Some(k);
                            break;
                        }
                    }
                    d.ok_or("no state's stack holds the line's kinds")?
                }
            },
        };
        let l = self.level_at(depth);
        match p.op {
            '+' => {
                l.st.kinds.insert(0, p.kind);
                l.subs.insert(0, Level::default());
            }
            '=' => {
                if !l.st.kinds.is_empty() {
                    l.st.kinds.remove(0);
                    l.subs.remove(0);
                }
                l.st.kinds.insert(0, p.kind);
                l.subs.insert(0, Level::default());
            }
            '-' => {
                if l.st.kinds.is_empty() {
                    return Err("a pop of an empty stack");
                }
                l.st.kinds.remove(0);
                l.subs.remove(0);
            }
            // the wrappers: their pops are their own lines
            '~' | '>' | ')' | '*' => {}
            _ => return Err("an op not known"),
        }
        // PopTo (both) and Pop(kind) end without an update of their own; PopAll and the rest update
        if !matches!(p.op, '~' | '>' | ')') {
            l.st.update(cams);
        }
        Ok(l.st.clone())
    }
}

/// What CanPushAiState asks beyond the stack (a Q line's fields).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PushIn {
    /// the controller's word at 0x264 (bits 8 and 9 refuse without flag 4)
    pub bits: u32,
    pub alive: bool,
    /// m_14 of the controller's stack (bit 2: a held script on it)
    pub m14: u32,
    /// the SEAL's current blend the stun's anim (data_003DEE40)
    pub stun: bool,
    /// a script on top: m_hold, m_mode, m_60, the AI's aware mode (GetAiAware)
    pub script: Option<(bool, i32, f32, i32)>,
    /// the top state's own answer as the port gave it (None: no state; Some(None): a breach's, not asked)
    pub own_rec: Option<Option<bool>>,
}

/// One `[ai] <id> Q` line.
#[derive(Clone, Debug, PartialEq)]
pub struct QLine {
    pub state: i32,
    pub flags: u32,
    pub r: bool,
    pub ra: u32,
    pub words: [u32; 3],
    pub group: Option<bool>,
    pub stack: Vec<i32>,
    pub i: PushIn,
}

pub fn parse_q(t: &[&str]) -> Option<QLine> {
    // Q <state> <flags> r <answer> ra <ra> b <bits> al <alive> cw <c> <m10> <m14> stun <0|1> own <0|1|-|b> grp <0|1|->
    //   sc <hold mode m60 aware | -> n <size> s <kinds>
    let at = |k: &str| t.iter().position(|x| *x == k);
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let int = |s: &str| s.parse::<i64>().ok();
    let state = int(t.first()?)? as i32;
    let flags = int(t.get(1)?)? as u32;
    let r = *t.get(at("r")? + 1)? == "1";
    let ra = hex(t.get(at("ra")? + 1)?)?;
    let bits = hex(t.get(at("b")? + 1)?)?;
    let alive = *t.get(at("al")? + 1)? == "1";
    let cw = at("cw")?;
    let words = [hex(t.get(cw + 1)?)?, hex(t.get(cw + 2)?)?, hex(t.get(cw + 3)?)?];
    let stun = *t.get(at("stun")? + 1)? == "1";
    let own = match *t.get(at("own")? + 1)? {
        "-" => None,
        "b" => Some(None),
        x => Some(Some(x == "1")),
    };
    let group = match *t.get(at("grp")? + 1)? {
        "-" => None,
        x => Some(x == "1"),
    };
    let sc = at("sc")?;
    let script = if t.get(sc + 1) == Some(&"-") {
        None
    } else {
        Some((
            *t.get(sc + 1)? == "1",
            int(t.get(sc + 2)?)? as i32,
            hexf(t.get(sc + 3)?)?,
            int(t.get(sc + 4)?)? as i32,
        ))
    };
    let ni = at("n")?;
    let n: usize = t.get(ni + 1)?.parse().ok()?;
    let stack = (0..n).map(|k| t.get(ni + 3 + k).and_then(|x| x.parse().ok())).collect::<Option<Vec<i32>>>()?;
    Some(QLine {
        state,
        flags,
        r,
        ra,
        words,
        group,
        stack,
        i: PushIn {
            bits,
            alive,
            m14: words[2],
            stun,
            script,
            own_rec: own,
        },
    })
}

/// The top state's own CanPushAiState (slot 0x1C), where it is written: the base's true, the deploy's
/// false, the vehicle's true, the script's (kinds 12 and 26 only when Pursuable: not held, its mode the
/// AI's aware mode, m_60 at least half a second). Err: the action's, the breach's, the surrender's and
/// the hostage's (their steps are not traced).
pub fn own_can_push(top: i32, state: i32, script: Option<(bool, i32, f32, i32)>) -> Result<bool, &'static str> {
    match top {
        SCRIPT => match state {
            12 | 26 => {
                let (hold, mode, m60, aware) = script.ok_or("a script on top without its fields")?;
                Ok(!hold && mode == aware && m60 >= 0.5)
            }
            _ => Ok(true),
        },
        DEPLOY => Ok(false),
        USEVEHICLE => Ok(true),
        ACTION | BREACH | SURRENDER | HOSTAGE => Err("the top state's own answer (its step: the record's)"),
        _ => Ok(true),
    }
}

/// `CSealCtrlAi::CanPushAiState(state, flags)` (0x5F5CD0): the suspension always; else not while the
/// controller sleeps or dozes (bits 8, 9) without flag 4, not for a dead SEAL; the stack's mask (flag 2
/// passes it), not the current kind again (flag 1 allows it); a held script (m_14 bit 2) keeps only the
/// urgent kinds (flag 8 passes it; a hostage only over a surrender); CQB always; the stun response not
/// while its anim plays; then the top state's own answer (`own`).
pub fn can_push(state: i32, flags: u32, st: &Stack, i: &PushIn, own: impl FnOnce() -> Result<bool, &'static str>) -> Result<bool, &'static str> {
    if state == SUSPENDED {
        return Ok(true);
    }
    let asleep = i.bits & 0x300 != 0;
    if asleep && flags & 4 == 0 {
        return Ok(false);
    }
    if !i.alive {
        return Ok(false);
    }
    let cur = st.top();
    let mut ok = flags & 2 != 0 || st.c & 1u32.wrapping_shl(state as u32) != 0;
    if ok && flags & 1 == 0 {
        ok = cur != state;
    }
    if ok {
        if flags & 8 == 0 && i.m14 & 4 != 0 {
            ok = match state {
                SCRIPT | HOLD | GOTO | ACTION | ANIMATE | DEPLOY | PATHRECOVER | STUNRESPONSE | SURRENDER | RELOAD
                | NOAMMO => true,
                HOSTAGE => cur == SURRENDER,
                _ => false,
            };
        }
        if state == CQBATTACK {
            ok = true;
        }
        if ok && state == STUNRESPONSE {
            ok = !i.stun;
        }
        if ok {
            // GetAiState: the unknown state (the base's answer) when the stack is empty
            ok = if st.kinds.is_empty() { true } else { own()? };
        }
    }
    Ok(ok)
}

/// A push's answer ours: CanPushAiState(kind) over `before` (the stack the asking function saw), its other
/// inputs the frame's Q line for that kind (the bits, alive, m_14, the stun, the group, a script's fields).
/// Err without one.
pub fn push_answer(kind: i32, before: &[i32], qs: &[QLine]) -> Result<bool, &'static str> {
    let q = qs.iter().find(|q| q.state == kind).ok_or("no Q line for the push")?;
    if q.stack != before {
        return Err("the Q line's stack is not the one asked over");
    }
    let mut st = Stack {
        kinds: before.to_vec(),
        ..Default::default()
    };
    st.update(q.group == Some(true));
    let top = st.top();
    can_push(kind, q.flags, &st, &q.i, || own_can_push(top, kind, q.i.script))
}

/// Lane S21: one state as func_005F7470 reads it (an `[ai] <id> Wu` line's group): its kind, m_flags, the line's
/// own CanAttack and Virtual40 answers (the port's, to hold ours to), the action's m_84 and the script's m_hold
/// (-1 for other kinds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WState {
    pub kind: i32,
    pub flags: u32,
    pub can_attack: bool,
    pub v40: bool,
    pub m84: i32,
    pub hold: i32,
}

/// Lane S21: one `[ai] <id> Wu` line -- func_005F7470 on the controller's own stack, when it updated (`x`, or the
/// word's bit 0): the word before, the states bottom up, the focus (m_660's kind, its entity set), the three
/// words after (m_c, m_10, m_14).
#[derive(Clone, Debug, PartialEq)]
pub struct WLine {
    pub x: i32,
    pub m14_before: u32,
    pub states: Vec<WState>,
    pub focus: (i32, bool),
    pub after: [u32; 3],
}

/// `Wu <x> <m14> n <k> [<kind> <flags> <ca> <v40> <m84> <hold>]... fo <kind> <set> -> <c> <m10> <m14>` (after the id).
pub fn parse_w(t: &[&str]) -> Option<WLine> {
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let int = |s: &str| s.parse::<i32>().ok();
    if *t.first()? != "Wu" {
        return None;
    }
    let x = int(t.get(1)?)?;
    let m14_before = hex(t.get(2)?)?;
    if *t.get(3)? != "n" {
        return None;
    }
    let n = int(t.get(4)?)? as usize;
    let mut states = Vec::with_capacity(n);
    let mut k = 5;
    for _ in 0..n {
        states.push(WState {
            kind: int(t.get(k)?)?,
            flags: hex(t.get(k + 1)?)?,
            can_attack: *t.get(k + 2)? == "1",
            v40: *t.get(k + 3)? == "1",
            m84: int(t.get(k + 4)?)?,
            hold: int(t.get(k + 5)?)?,
        });
        k += 6;
    }
    if *t.get(k)? != "fo" || *t.get(k + 3)? != "->" {
        return None;
    }
    let focus = (int(t.get(k + 1)?)?, *t.get(k + 2)? == "1");
    let after = [hex(t.get(k + 4)?)?, hex(t.get(k + 5)?)?, hex(t.get(k + 6)?)?];
    Some(WLine {
        x,
        m14_before,
        states,
        focus,
        after,
    })
}

/// A state's CanAttack (slot 0x24) by its kind and flags, as the classes write it (ai_states.h, seal_aistate.cpp):
/// false for the CQB attack (14), the suspended state (18), the deploy (4), the surrender (6), the hostage (23), the
/// path recovery (16), the rescued (17), the stun response (28), the no-ammunition (21) and the reload (20) states;
/// the action (11) while it waits on no object (`m_84 == 0`); the pursuit (12) without its flag 1; the event (25)
/// without its flags 4 and 8; every other kind the base's true.
pub fn can_attack(s: &WState) -> bool {
    match s.kind {
        4 | 6 | 14 | 16 | 17 | 18 | 20 | 21 | 23 | 28 => false,
        11 => s.m84 == 0,
        12 => s.flags & 1 == 0,
        25 => s.flags & 0xC == 0,
        _ => true,
    }
}

/// A state's slot 0x40 (the focus): the goto (8) always, the hold (2) until its flag 0x100; the rest the base's false.
pub fn virtual40(s: &WState) -> bool {
    match s.kind {
        8 => true,
        2 => s.flags & 0x100 == 0,
        _ => false,
    }
}

/// func_005F7470's update (seal_aistate.cpp): from the bottom state up, m_14's bit 1 ("may attack") kept while
/// every state can attack, bit 0x10 for a state with a focus while the controller's focus (m_660) has a place --
/// kind 1 with its entity, or kind 2 -- the breach clearing it, bit 4 for a held script; every state's push mask
/// ANDed into m_c, its kind's bit into m_10; a group with cameras leaves m_c 0x100. Returns (m_c, m_10, m_14).
pub fn update_word(states: &[WState], focus: (i32, bool), group_cams: bool) -> [u32; 3] {
    let mut m14 = 2u32;
    let mut c = u32::MAX;
    let mut m10 = 0u32;
    let has_focus = match focus.0 {
        1 => focus.1,
        2 => true,
        _ => false,
    };
    for s in states {
        if !can_attack(s) {
            m14 &= !2;
        }
        if virtual40(s) && has_focus {
            m14 |= 0x10;
        }
        match s.kind {
            10 => m14 &= !0x10,
            SCRIPT => {
                if s.hold > 0 {
                    m14 |= 4;
                }
            }
            _ => {}
        }
        c &= push_mask(s.kind);
        m10 |= 1u32.wrapping_shl(s.kind as u32);
    }
    if group_cams {
        c = 0x100;
    }
    [c, m10, m14]
}
