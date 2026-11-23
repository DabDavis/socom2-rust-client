//! Lane S17: CSealCtrl's goal and look words and the calls that write them -- `SetGoalPos(point)`,
//! `SetGoalDir`, `ClearGoal` (seal_ai.cpp, OVL2 0x56DAA0, 0x56D920, 0x56DCA0) and the look's setters,
//! `ClearLook` and `SetDefaultLookParams` (seal_look.cpp, OVL2 0x600D40-0x601870) -- held to the port's
//! `[ai] <id> G|H|X|l` lines (socom-port lane S17: each call's arguments, the words before and after, its
//! answer, the draws inside), and the words StateTick leaves for the move (`[ai] <id> t`).
//!
//! Where a call reads what the words do not hold, the line's own copy is used and named: the SEAL's facing
//! (SetGoalDir's dot product: the node matrix's third row, the line's `fwd`), the SEAL's place
//! (SetLookPosW's distance test, `at`), the cell's centre (the cell overload: AiMaps, refused) and the
//! draws (the record's `[rand]` values, in order).

use crate::record::hexf;

pub type V3 = [f32; 3];

/// The goal: `m_goal_type`, `m_goal_pos_valid`, `m_goal_dir_valid`, `m_goal_pos`, `m_goal_dir`,
/// `m_goal_tolerance` (the goal's timer, ClearGoal's third store, is not traced).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Goal {
    pub kind: i32,
    pub pos_valid: bool,
    pub dir_valid: bool,
    pub pos: V3,
    pub dir: V3,
    pub tolerance: f32,
}

impl Goal {
    pub fn bits(&self) -> (i32, bool, bool, [u32; 7]) {
        let p = self.pos.map(f32::to_bits);
        let d = self.dir.map(f32::to_bits);
        (self.kind, self.pos_valid, self.dir_valid, [p[0], p[1], p[2], d[0], d[1], d[2], self.tolerance.to_bits()])
    }
    /// `<kind> <pos valid> <dir valid> <pos xyz> <dir xyz> <tolerance>` (the lines' `gl` group)
    pub fn parse(t: &[&str]) -> Option<Goal> {
        let f = |k: usize| t.get(k).and_then(|x| hexf(x));
        Some(Goal {
            kind: t.first()?.parse().ok()?,
            pos_valid: *t.get(1)? == "1",
            dir_valid: *t.get(2)? == "1",
            pos: [f(3)?, f(4)?, f(5)?],
            dir: [f(6)?, f(7)?, f(8)?],
            tolerance: f(9)?,
        })
    }
}

/// `CSealCtrl::SetGoalPos(type, const CPnt3D *, tolerance)`: a point as the goal unless a goal of a higher
/// kind is set; none clears the point, and the kind with it once no direction is left. A point of another
/// kind clears the direction (SetGoalDir(kind, 0)).
pub fn set_goal_pos(g: &mut Goal, kind: i32, pos: Option<V3>, tolerance: f32) -> bool {
    if g.kind > kind {
        return false;
    }
    match pos {
        Some(p) => {
            g.pos = p;
            g.tolerance = tolerance;
            g.pos_valid = true;
            if g.dir_valid && g.kind != kind {
                set_goal_dir(g, g.kind, None, false, [0.0; 2]);
            }
            g.kind = kind;
        }
        None => {
            g.pos_valid = false;
            if !g.dir_valid {
                g.kind = 0;
            }
        }
    }
    true
}

/// `CSealCtrl::SetGoalDir(type, dir, flat)`: a direction as the goal unless a goal of a higher kind is set
/// -- flattened, made a unit vector unless it came flat and asked to stay so, a point of another kind
/// cleared; the facing's dot product with it handed back (1 when refused). `fwd` is the node matrix's
/// `-m[2][0], -m[2][2]`. None clears the direction, and the kind once no point is left.
pub fn set_goal_dir(g: &mut Goal, kind: i32, dir: Option<V3>, flat: bool, fwd: [f32; 2]) -> f32 {
    let mut dot = 1.0f32;
    if kind < g.kind {
        return dot;
    }
    match dir {
        Some(d) => {
            g.dir = [d[0], 0.0, d[2]];
            if !flat || d[1] != 0.0 {
                let len = (g.dir[0] * g.dir[0] + g.dir[2] * g.dir[2]).sqrt();
                if len != 0.0 {
                    let inv = 1.0 / len;
                    g.dir[0] *= inv;
                    g.dir[2] *= inv;
                }
            }
            g.dir_valid = true;
            dot = fwd[0] * g.dir[0] + fwd[1] * g.dir[2];
            if g.pos_valid && g.kind != kind {
                set_goal_pos(g, g.kind, None, 0.0);
            }
            g.kind = kind;
        }
        None => {
            g.dir_valid = false;
            if !g.pos_valid {
                g.kind = 0;
            }
        }
    }
    dot
}

/// `CSealCtrl::ClearGoal(type)`: of the kind given, or whatever is set (GOAL_NONE): the point and the
/// direction dropped (the goal's timer stopped too, not traced).
pub fn clear_goal(g: &mut Goal, kind: i32) {
    let kind = if kind == 0 { g.kind } else { kind };
    if g.kind == kind {
        set_goal_pos(g, kind, None, 3.0);
        set_goal_dir(g, kind, None, false, [0.0; 2]);
    }
}

/// Lane ai20: the goal's kind as far as "above GOAL_SHOOT (4)" -- the only thing AttackTick's `SetGoalDir(4, ..)`
/// (the aim's cone) reads of the words it is handed (a kind above refuses the direction: the dot 1). Exact from the
/// kind-5/6 calls and ClearGoal(GOAL_NONE) alone: with the kind above 4 every call of a lower kind is refused
/// (SetGoalPos/SetGoalDir test `m_goal_type > type`) and a ClearGoal of another kind matches nothing; with it 4 or
/// under, a call of kind 4 or under leaves it 4 or under. Held by `tests/goalkind_record.rs` (every outermost call's
/// before, the ai17 records).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum High {
    /// the kind 4 or under (which one is not carried)
    #[default]
    AtMost4,
    /// GOAL_AVOID (5) or GOAL_RECOVER (6), with whether a point / a direction is held (the kind falls to 0 once
    /// neither is)
    Above { kind: i32, pos: bool, dir: bool },
}

impl High {
    /// From a kind read whole. Above 4 the pos/dir validity are unknown from the kind alone: taken both held, the
    /// conservative reading for [`High::above4`] (a lone clear of one of them then keeps it above 4).
    pub fn from_kind(kind: i32) -> High {
        if kind > 4 { High::Above { kind, pos: true, dir: true } } else { High::AtMost4 }
    }
    pub fn above4(&self) -> bool {
        matches!(self, High::Above { .. })
    }
    /// One call of the goal's (its kind and whether it sets or clears), as [`set_goal_pos`] / [`set_goal_dir`] /
    /// [`clear_goal`] do it to the kind.
    pub fn call(&mut self, op: &GoalOp) {
        let (kind, set_pos, set_dir) = match op {
            GoalOp::Pos { kind, pos, .. } => (*kind, Some(pos.is_some()), None),
            GoalOp::Dir { kind, dir, .. } => (*kind, None, Some(dir.is_some())),
            GoalOp::Clear { kind } => {
                if let High::Above { kind: k, .. } = *self
                    && (*kind == 0 || *kind == k)
                {
                    *self = High::AtMost4;
                }
                return;
            }
        };
        match *self {
            High::Above { kind: k, pos, dir } => {
                if kind < k {
                    return;
                }
                let (mut p, mut d) = (pos, dir);
                if let Some(s) = set_pos {
                    p = s;
                    if s && kind != k {
                        d = false;
                    }
                }
                if let Some(s) = set_dir {
                    d = s;
                    if s && kind != k {
                        p = false;
                    }
                }
                let set = set_pos == Some(true) || set_dir == Some(true);
                *self = if set {
                    High::Above { kind, pos: p, dir: d }
                } else if p || d {
                    High::Above { kind: k, pos: p, dir: d }
                } else {
                    High::AtMost4
                };
            }
            High::AtMost4 => {
                if kind > 4 && (set_pos == Some(true) || set_dir == Some(true)) {
                    *self = High::Above { kind, pos: set_pos == Some(true), dir: set_dir == Some(true) };
                }
            }
        }
    }
}

/// CSealCtrl's look and scan words (seal_look.cpp's CSealLook view, 0x18-0x63), as the `lk` group's 19 words.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub timer: f32,
    /// `m_look_rate`, an Rfloat: the minimum and the range
    pub rate: [f32; 2],
    pub mode: i8,
    pub kind: u8,
    /// the two bytes after the kind (padding: carried)
    pub pad: u16,
    pub data: V3,
    pub mdir: V3,
    pub bias: V3,
    pub flags: u32,
    pub scan_angle: f32,
    /// `m_scan_timer`: min, range, timer
    pub scan_timer: [f32; 3],
    pub scan_limits: f32,
}

pub const LOOK_POSW: u8 = 1;
pub const LOOK_DIRW: u8 = 2;
pub const LOOK_DIRR: u8 = 3;

impl Look {
    pub fn from_words(w: &[u32; 19]) -> Look {
        let f = |i: usize| f32::from_bits(w[i]);
        Look {
            timer: f(0),
            rate: [f(1), f(2)],
            mode: (w[3] & 0xff) as u8 as i8,
            kind: (w[3] >> 8 & 0xff) as u8,
            pad: (w[3] >> 16) as u16,
            data: [f(4), f(5), f(6)],
            mdir: [f(7), f(8), f(9)],
            bias: [f(10), f(11), f(12)],
            flags: w[13],
            scan_angle: f(14),
            scan_timer: [f(15), f(16), f(17)],
            scan_limits: f(18),
        }
    }
    pub fn words(&self) -> [u32; 19] {
        let b = |x: f32| x.to_bits();
        [
            b(self.timer),
            b(self.rate[0]),
            b(self.rate[1]),
            (self.mode as u8 as u32) | (self.kind as u32) << 8 | (self.pad as u32) << 16,
            b(self.data[0]),
            b(self.data[1]),
            b(self.data[2]),
            b(self.mdir[0]),
            b(self.mdir[1]),
            b(self.mdir[2]),
            b(self.bias[0]),
            b(self.bias[1]),
            b(self.bias[2]),
            self.flags,
            b(self.scan_angle),
            b(self.scan_timer[0]),
            b(self.scan_timer[1]),
            b(self.scan_timer[2]),
            b(self.scan_limits),
        ]
    }
}

/// What the look reads beyond its words (OVL2 data): `CAiTimer::infinite` (0x65A858) and the closest a
/// point looked at may be, squared, in the ground plane (data_00650DA0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookConsts {
    pub infinite: f32,
    pub min_dist_sq: f32,
    /// lane S21, the base CreepTick's drops (the goal carried between frames): data_006501D8 (nearer than
    /// this the point is not yet "arrived" for the turn), data_006501E0 / 006501E8 (the turn's goal and its
    /// tolerance: the direction dropped)
    pub creep_near: f32,
    pub dir_goal: f32,
    pub dir_eps: f32,
}

impl LookConsts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<LookConsts> {
        let w = |va: u32| zsealetc.at(va, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        Some(LookConsts {
            infinite: w(0x0065_A858)?,
            min_dist_sq: w(0x0065_0DA0)?,
            creep_near: w(0x0065_01D8)?,
            dir_goal: w(0x0065_01E0)?,
            dir_eps: w(0x0065_01E8)?,
        })
    }
}

/// The draws a call takes, in order (the record's `[rand]` values); running out refuses.
pub struct Draws<'a> {
    pub v: &'a [i32],
    pub used: usize,
}

impl Draws<'_> {
    pub fn next(&mut self) -> Result<i32, &'static str> {
        let r = *self.v.get(self.used).ok_or("a draw the record does not have")?;
        self.used += 1;
        Ok(r)
    }
    /// Rfloat's `operator float` / CAiTimer::Period: the minimum, plus a random part of the range when
    /// there is one (`4.656613e-10f * (float)rand()`)
    pub fn rfloat(&mut self, min: f32, range: f32) -> Result<f32, &'static str> {
        if range == 0.0 {
            return Ok(min);
        }
        let r = 4.656_613e-10f32 * self.next()? as f32;
        Ok(min + range * r)
    }
}

/// (lane ai28) Where a look call's draws come from: a record's values in order ([`Draws`]) or the game's stream live
/// ([`LiveDraws`]).
pub trait DrawSrc {
    fn next(&mut self) -> Result<i32, &'static str>;
    /// Rfloat's `operator float`: the minimum, plus a random part of the range when there is one
    fn rfloat(&mut self, min: f32, range: f32) -> Result<f32, &'static str> {
        if range == 0.0 {
            return Ok(min);
        }
        let r = 4.656_613e-10f32 * self.next()? as f32;
        Ok(min + range * r)
    }
}

impl DrawSrc for Draws<'_> {
    fn next(&mut self) -> Result<i32, &'static str> {
        Draws::next(self)
    }
}

/// (lane ai28) The game's rand() stream live; `used` counts the draws taken.
pub struct LiveDraws<'a> {
    pub rand: &'a mut dyn FnMut() -> i32,
    pub used: usize,
}

impl DrawSrc for LiveDraws<'_> {
    fn next(&mut self) -> Result<i32, &'static str> {
        self.used += 1;
        Ok((self.rand)())
    }
}

/// `Rfloat(min, max)`: the minimum and the range `max - min`.
fn rf(min: f32, max: f32) -> [f32; 2] {
    [min, max - min]
}

/// `CSealCtrl::SetDefaultLookParams(look, changed)`.
pub fn set_default_look_params(l: &mut Look, k: &LookConsts, look: i32, changed: bool, d: &mut dyn DrawSrc) -> Result<(), &'static str> {
    let [a, b] = rf(1.0, 3.0);
    l.timer = d.rfloat(a, b)?;
    l.flags = 0x80;
    l.bias = [0.0; 3];
    let scan = |l: &mut Look, d: &mut dyn DrawSrc, min: f32, max: f32| -> Result<(), &'static str> {
        l.scan_angle = l.scan_limits;
        let [m, r] = rf(min, max);
        l.scan_timer[0] = m;
        l.scan_timer[1] = r;
        l.scan_timer[2] = d.rfloat(m, r)?;
        Ok(())
    };
    match look {
        0 => {
            if changed {
                scan(l, d, 4.0, 7.0)?;
            }
            l.rate = rf(0.1, 0.3);
            l.timer = k.infinite;
            l.flags |= 6;
        }
        3 => {
            l.rate = rf(0.5, 0.8);
            l.timer = k.infinite;
        }
        6 => {
            if changed {
                scan(l, d, 0.5, 1.2)?;
            }
            l.rate = [0.8, 0.0];
            l.flags |= 0xa;
        }
        8 => {
            let [m, r] = rf(1.0, 2.5);
            l.timer = d.rfloat(m, r)?;
            l.rate = [1.0, 0.0];
        }
        4 | 5 => {
            if changed {
                scan(l, d, 0.5, 2.5)?;
            }
            l.flags |= 5;
            l.rate = [0.8, 0.0];
        }
        1 => {
            l.rate = [0.8, 0.0];
            l.timer = 0.25;
        }
        7 | 11 => {
            l.flags |= 1;
            l.rate = [1.0, 0.0];
            l.timer = k.infinite;
        }
        9 => {
            l.flags |= 5;
            l.rate = [1.0, 0.0];
            l.timer = 3.0;
            if changed {
                // SetScanRate(0.25), SetScanAngle(15 degrees)
                l.scan_timer = [0.25, 0.0, 0.25];
                l.scan_angle = 0.261_799_4;
            }
        }
        10 => {
            l.rate = [1.0, 0.0];
            l.timer = k.infinite;
        }
        _ => {}
    }
    if l.mode as i32 != look || changed {
        l.mode = look as i8;
    }
    Ok(())
}

/// `CPnt3D::Normalize(out)`: nothing written for a zero vector; the length.
fn normalize_into(v: V3, out: &mut V3) -> f32 {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        *out = [v[0] * inv, v[1] * inv, v[2] * inv];
    }
    len
}

/// A look call as the `l` line names it.
#[derive(Clone, Debug, PartialEq)]
pub enum LookOp {
    /// SetLookPosW(look, point): the point, the SEAL's place
    Pos { pos: V3, at: V3 },
    /// SetLookPosW(look, cell): the cell's word, the SEAL's m_mapLoc
    Cell { loc: u32, ml: u32 },
    /// SetLookDirW(look, vector, exact)
    DirW { dir: V3, exact: bool },
    /// SetLookDirW(look, map direction)
    DirMap { dir: u32 },
    /// SetLookDirR(look, vector, exact)
    DirR { dir: V3, exact: bool },
    Clear,
    ScanAngle(f32),
    Timer(f32),
    ScanRate(f32),
    Rate(f32),
    Flags(u32),
    Modify { set: u32, clear: u32 },
    /// SetDefaultLookParams(look, changed)
    Defaults { changed: bool },
}

/// One look call: from the words before, the words after and its answer.
pub fn look_call(l: &mut Look, k: &LookConsts, look: i32, op: &LookOp, d: &mut dyn DrawSrc) -> Result<bool, &'static str> {
    let kind_set = |l: &mut Look, d: &mut dyn DrawSrc, kind: u8| -> Result<(), &'static str> {
        let changed = l.kind != kind;
        l.kind = kind;
        set_default_look_params(l, k, look, changed, d)
    };
    match op {
        LookOp::Pos { pos, at } => {
            let ok = look >= l.mode as i32;
            if ok {
                let dx = at[0] - pos[0];
                let dz = at[2] - pos[2];
                let sq = dx * dx + 0.0 * 0.0 + dz * dz;
                if sq < k.min_dist_sq {
                    return Ok(false);
                }
                l.data = *pos;
                kind_set(l, d, LOOK_POSW)?;
            }
            Ok(ok)
        }
        LookOp::Cell { loc, ml } => {
            let ok = look >= l.mode as i32;
            if ok && loc != ml {
                return Err("SetLookPosW(cell): the cell's centre (AiMaps.GetCellCenter)");
            }
            Ok(ok)
        }
        LookOp::DirW { dir, exact } | LookOp::DirR { dir, exact } => {
            let ok = look >= l.mode as i32;
            if ok {
                if *exact {
                    l.data = *dir;
                } else {
                    let old = l.data;
                    if !(normalize_into(*dir, &mut l.data) > 0.1) {
                        l.data = old;
                        return Ok(false);
                    }
                }
                kind_set(l, d, if matches!(op, LookOp::DirW { .. }) { LOOK_DIRW } else { LOOK_DIRR })?;
            }
            Ok(ok)
        }
        LookOp::DirMap { dir } => {
            let v = crate::aimap::dir_vec(*dir).ok_or("a map direction past NW")?;
            let ok = look >= l.mode as i32;
            if ok {
                l.data = v;
                kind_set(l, d, LOOK_DIRW)?;
            }
            Ok(ok)
        }
        LookOp::Clear => {
            if look == -1 || look == l.mode as i32 {
                let changed = l.kind != LOOK_DIRR;
                l.data = [0.0, 0.0, -1.0];
                l.kind = LOOK_DIRR;
                l.mode = 0;
                l.timer = k.infinite;
                l.flags = 0;
                set_default_look_params(l, k, 0, changed, d)?;
            }
            Ok(true)
        }
        LookOp::ScanAngle(a) => {
            l.scan_angle = *a;
            Ok(true)
        }
        LookOp::Timer(t) => {
            l.timer = *t;
            Ok(true)
        }
        LookOp::ScanRate(r) => {
            l.scan_timer = [*r, 0.0, *r];
            Ok(true)
        }
        LookOp::Rate(r) => {
            l.rate = [*r, 0.0];
            Ok(true)
        }
        LookOp::Flags(f) => {
            l.flags = *f;
            Ok(true)
        }
        LookOp::Modify { set, clear } => {
            l.flags &= !clear;
            l.flags |= set;
            Ok(true)
        }
        LookOp::Defaults { changed } => {
            set_default_look_params(l, k, look, *changed, d)?;
            Ok(true)
        }
    }
}

/// A goal call as its line names it.
#[derive(Clone, Debug, PartialEq)]
pub enum GoalOp {
    /// `G`: SetGoalDir(kind, dir, flat) with the facing
    Dir { kind: i32, dir: Option<V3>, flat: bool, fwd: [f32; 2], dot: f32 },
    /// `H`: SetGoalPos(kind, point, tolerance)
    Pos { kind: i32, pos: Option<V3>, tolerance: f32, r: bool },
    /// `X`: ClearGoal(kind)
    Clear { kind: i32 },
}

/// One traced call of the goal's or the look's.
#[derive(Clone, Debug)]
pub enum Call {
    Goal { op: GoalOp, before: Goal, after: Goal },
    Look { op: LookOp, look: i32, before: Look, after: Look, r: bool, draws: Vec<i32> },
}

/// A call's line: the SEAL, the frame, its depth (0 the outermost), its return address and the call.
#[derive(Clone, Debug)]
pub struct CallLine {
    pub id: u32,
    pub frame: usize,
    pub depth: i32,
    pub ra: u32,
    pub call: Call,
}

/// `[ai] <id> t`: the words StateTick left (the move's inputs).
#[derive(Clone, Debug)]
pub struct AfterState {
    pub id: u32,
    pub frame: usize,
    pub mode: u8,
    pub state: i32,
    pub goal: Goal,
    pub look_mode: i32,
}

#[derive(Default)]
pub struct GoalRecord {
    pub calls: Vec<CallLine>,
    pub after_state: Vec<AfterState>,
    /// the `p` lines' goal per (frame, id) and look mode (PreTick's entry)
    pub entry: std::collections::BTreeMap<(usize, u32), (Goal, i32)>,
    /// the lines read that did not parse
    pub bad: usize,
    /// every SEAL's `p` (PreTick's entry), call and `t` line in the record's order
    pub seq: Vec<Seq>,
    /// lane S21: the `p` lines' mode per (frame, id); the base CreepTick's entries (`K`: the SEAL, walk, m_posW)
    /// and PreTick's returns (`g`: the SEAL, the mode, the turn throttle's goal thg[2])
    pub entry_mode: std::collections::BTreeMap<(usize, u32), u8>,
    pub creeps: Vec<(u32, bool, V3)>,
    pub returns: Vec<(u32, u8, f32)>,
}

/// A line in the record's order: PreTick's entry (`p`, a key into `entry`), a call (an index into
/// `calls`), StateTick's end (`t`, an index into `after_state`).
#[derive(Clone, Copy, Debug)]
pub enum Seq {
    Entry(usize, u32),
    Call(usize),
    After(usize),
    /// lane S21: an index into `creeps`, into `returns`
    Creep(usize),
    Return(usize),
}

fn words19(t: &[&str]) -> Option<[u32; 19]> {
    let mut w = [0u32; 19];
    for (i, x) in w.iter_mut().enumerate() {
        *x = u32::from_str_radix(t.get(i)?, 16).ok()?;
    }
    Some(w)
}

fn after_kw<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    t.iter().position(|x| *x == k).map(|i| &t[i + 1..])
}

fn parse_call(t: &[&str], rands: &[i32]) -> Option<(i32, u32, Call)> {
    let dp = after_kw(t, "dp")?.first()?.parse().ok()?;
    let ra = u32::from_str_radix(after_kw(t, "ra")?.first()?, 16).ok()?;
    let f = |k: usize| t.get(k).and_then(|x| hexf(x));
    let arrow = t.iter().position(|x| *x == "->")?;
    let call = match t[0] {
        "G" => {
            let gl = t.iter().position(|x| *x == "gl")?;
            let op = GoalOp::Dir {
                kind: t[1].parse().ok()?,
                dir: (t[2] == "1").then_some([f(3)?, f(4)?, f(5)?]),
                flat: t[6] == "1",
                fwd: [f(8)?, f(9)?],
                dot: hexf(after_kw(t, "dot")?.first()?)?,
            };
            Call::Goal { op, before: Goal::parse(&t[gl + 1..])?, after: Goal::parse(&t[arrow + 1..])? }
        }
        "H" => {
            let gl = t.iter().position(|x| *x == "gl")?;
            let op = GoalOp::Pos {
                kind: t[1].parse().ok()?,
                pos: (t[2] == "1").then_some([f(3)?, f(4)?, f(5)?]),
                tolerance: f(6)?,
                r: after_kw(&t[arrow..], "r")?.first()? == &"1",
            };
            Call::Goal { op, before: Goal::parse(&t[gl + 1..])?, after: Goal::parse(&t[arrow + 1..])? }
        }
        "X" => Call::Goal {
            op: GoalOp::Clear { kind: t[1].parse().ok()? },
            before: Goal::parse(&t[3..])?,
            after: Goal::parse(&t[arrow + 1..])?,
        },
        "l" => {
            let look: i32 = t[2].parse().ok()?;
            let a = &t[3..];
            let fa = |k: usize| a.get(k).and_then(|x| hexf(x));
            let op = match t[1] {
                "P" => LookOp::Pos { pos: [fa(0)?, fa(1)?, fa(2)?], at: [fa(4)?, fa(5)?, fa(6)?] },
                "C" => LookOp::Cell {
                    loc: u32::from_str_radix(a.first()?, 16).ok()?,
                    ml: u32::from_str_radix(a.get(2)?, 16).ok()?,
                },
                "W" => LookOp::DirW { dir: [fa(0)?, fa(1)?, fa(2)?], exact: *a.get(3)? == "1" },
                "R" => LookOp::DirR { dir: [fa(0)?, fa(1)?, fa(2)?], exact: *a.get(3)? == "1" },
                "D" => LookOp::DirMap { dir: a.first()?.parse().ok()? },
                "X" => LookOp::Clear,
                "A" => LookOp::ScanAngle(fa(0)?),
                "T" => LookOp::Timer(fa(0)?),
                "S" => LookOp::ScanRate(fa(0)?),
                "K" => LookOp::Rate(fa(0)?),
                "F" => LookOp::Flags(u32::from_str_radix(a.first()?, 16).ok()?),
                "M" => LookOp::Modify {
                    set: u32::from_str_radix(a.first()?, 16).ok()?,
                    clear: u32::from_str_radix(a.get(1)?, 16).ok()?,
                },
                "O" => LookOp::Defaults { changed: *a.first()? == "1" },
                _ => return None,
            };
            let lk0 = t.iter().position(|x| *x == "lk")?;
            let after_t = &t[arrow..];
            let r = after_kw(after_t, "r")?.first()? == &"1";
            let lk1 = after_t.iter().position(|x| *x == "lk")?;
            let nd: usize = after_kw(after_t, "nd")?.first()?.parse().ok()?;
            let draws = rands.get(rands.len().checked_sub(nd)?..)?.to_vec();
            Call::Look {
                op,
                look,
                before: Look::from_words(&words19(&t[lk0 + 1..])?),
                after: Look::from_words(&words19(&after_t[lk1 + 1..])?),
                r,
                draws,
            }
        }
        _ => return None,
    };
    Some((dp, ra, call))
}

/// The record's goal and look lines (and the `t` and `p` lines' words), the `[rand]` values kept for the
/// look's draws.
pub fn parse(log: &str) -> GoalRecord {
    let mut r = GoalRecord::default();
    let mut frame = 0usize;
    let mut rands: Vec<i32> = Vec::new();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        if let Some(rest) = line.strip_prefix("[rand] ") {
            let mut it = rest.split_whitespace();
            if it.next() != Some("seed")
                && let Some(v) = it.next().and_then(|x| x.parse().ok())
            {
                rands.push(v);
                if rands.len() > 4096 {
                    rands.drain(..2048);
                }
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
            continue;
        };
        match *kind {
            "G" | "H" | "X" | "l" => match parse_call(&t[1..], &rands) {
                Some((depth, ra, call)) => {
                    r.seq.push(Seq::Call(r.calls.len()));
                    r.calls.push(CallLine { id, frame, depth, ra, call })
                }
                None => r.bad += 1,
            },
            "t" => {
                let m = after_kw(&t, "mode");
                let parsed = (|| {
                    Some(AfterState {
                        id,
                        frame,
                        mode: m?.first()?.parse().ok()?,
                        state: after_kw(&t, "as")?.first()?.parse().ok()?,
                        goal: Goal::parse(after_kw(&t, "gl")?)?,
                        look_mode: after_kw(&t, "look")?.first()?.parse().ok()?,
                    })
                })();
                match parsed {
                    Some(a) => {
                        r.seq.push(Seq::After(r.after_state.len()));
                        r.after_state.push(a)
                    }
                    None => r.bad += 1,
                }
            }
            "p" => {
                let parsed = (|| Some((Goal::parse(after_kw(&t, "gl")?)?, after_kw(&t, "look")?.first()?.parse().ok()?)))();
                if let Some(e) = parsed {
                    r.entry.insert((frame, id), e);
                    if let Some(m) = after_kw(&t, "mode").and_then(|m| m.first()?.parse().ok()) {
                        r.entry_mode.insert((frame, id), m);
                    }
                    r.seq.push(Seq::Entry(frame, id));
                }
            }
            "K" => {
                let parsed = (|| Some((*t.get(2)? == "1", [hexf(t.get(5)?)?, hexf(t.get(6)?)?, hexf(t.get(7)?)?])))();
                match parsed {
                    Some((walk, pos)) => {
                        r.seq.push(Seq::Creep(r.creeps.len()));
                        r.creeps.push((id, walk, pos));
                    }
                    None => r.bad += 1,
                }
            }
            "g" => {
                let parsed = (|| Some((after_kw(&t, "mode")?.first()?.parse().ok()?, hexf(after_kw(&t, "thg")?.get(2)?)?)))();
                match parsed {
                    Some((mode, thg2)) => {
                        r.seq.push(Seq::Return(r.returns.len()));
                        r.returns.push((id, mode, thg2));
                    }
                    None => r.bad += 1,
                }
            }
            _ => {}
        }
    }
    r
}

/// One goal call replayed from its line's words before: ours after (and the dot / the answer).
pub fn replay_goal(op: &GoalOp, before: &Goal) -> (Goal, Option<f32>, Option<bool>) {
    let mut g = *before;
    match op {
        GoalOp::Dir { kind, dir, flat, fwd, .. } => {
            let d = set_goal_dir(&mut g, *kind, *dir, *flat, *fwd);
            (g, Some(d), None)
        }
        GoalOp::Pos { kind, pos, tolerance, .. } => {
            let r = set_goal_pos(&mut g, *kind, *pos, *tolerance);
            (g, None, Some(r))
        }
        GoalOp::Clear { kind } => {
            clear_goal(&mut g, *kind);
            (g, None, None)
        }
    }
}

/// What [`state_tick_words`] found: per SEAL, the `t` lines whose goal and look mode the calls since
/// PreTick's entry give (ours: each outermost call run on our words with its line's arguments), and the
/// first that did not.
#[derive(Clone, Debug, Default)]
pub struct WordsReport {
    pub t_lines: usize,
    pub goal_same: usize,
    pub look_same: usize,
    pub first_goal: Option<String>,
    pub first_look: Option<String>,
    pub refused: std::collections::BTreeMap<&'static str, usize>,
    pub calls_run: usize,
    /// ours at each `t` line, by (frame, SEAL): the goal and the look mode
    pub ours: std::collections::HashMap<(usize, u32), (Goal, i32)>,
    /// lane S21: the goal and look mode carried from the last frame (the calls after StateTick -- the move's,
    /// ScanTick's, the zanim's -- run on ours) against each `p` line after the first: agreeing, and the first
    /// that does not (the `p` line's taken there)
    pub entries: usize,
    pub entry_same: usize,
    pub entry_look_same: usize,
    pub first_entry: Option<String>,
    /// the frames whose entry parted, by what parted
    pub entry_diffs: Vec<(usize, String)>,
}

/// The goal and look mode StateTick leaves, ours: from the `p` line's words, every outermost call between
/// it and the `t` line run on this side's words (a look call on the line's other words, our mode in them),
/// the arguments the line's. `skip_clear` (a negative control) leaves ClearGoal out.
pub fn state_tick_words(rec: &GoalRecord, k: &LookConsts, id: u32, skip_clear: bool) -> WordsReport {
    state_tick_words_with(rec, k, id, skip_clear, false)
}

/// [`state_tick_words`] with `carry_off` (lane S21's negative control): the move's own writes between StateTick
/// and the next entry (the creep's drops, CTMove's tolerance) left out of the carried goal.
pub fn state_tick_words_with(rec: &GoalRecord, k: &LookConsts, id: u32, skip_clear: bool, carry_off: bool) -> WordsReport {
    let mut w = WordsReport::default();
    let mut cur: Option<(Goal, i32)> = None;
    // lane S21: the mode StateTick left (the creep's turn test: mode 7), the mode PreTick returned in (CTMove's
    // mode 5 set between the frames), the creep's turn test awaiting its throttle (the `g` line's)
    let mut t_mode: u8 = 0;
    let mut ret_mode: Option<u8> = None;
    let mut pending_turn = false;
    for s in &rec.seq {
        match *s {
            Seq::Creep(ci) => {
                let (cid, walk, pos) = rec.creeps[ci];
                if cid != id {
                    continue;
                }
                let Some((g, _)) = cur.as_mut() else { continue };
                pending_turn = false;
                if carry_off {
                    continue;
                }
                // the base CreepTick's own writes (not calls): the point dropped within its tolerance (walking),
                // the turn's test -- the direction dropped once the turn throttle is close to its goal (below)
                if !(g.pos_valid || g.dir_valid) {
                    continue;
                }
                let mut arrived = true;
                if g.pos_valid && walk {
                    let dx = g.pos[0] - pos[0];
                    let dz = g.pos[2] - pos[2];
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist < k.creep_near {
                        arrived = false;
                    }
                    if dist <= g.tolerance {
                        g.pos_valid = false;
                        arrived = true;
                    }
                }
                pending_turn = g.dir_valid && (!g.pos_valid || arrived || t_mode == 7);
            }
            Seq::Return(ri) => {
                let (rid, mode, thg2) = rec.returns[ri];
                if rid != id {
                    continue;
                }
                ret_mode = Some(mode);
                if pending_turn && let Some((g, _)) = cur.as_mut() {
                    let d = thg2 - k.dir_goal;
                    if d >= -k.dir_eps && d <= k.dir_eps {
                        g.dir_valid = false;
                    }
                }
                pending_turn = false;
            }
            Seq::Entry(f, i) if i == id => {
                let rec_e = rec.entry.get(&(f, i)).copied();
                // CTMove::Begin (the zanim's ai::MOVE, between the frames: mode 5 on this entry and not on the last
                // return) writes the tolerance 1 after its calls
                if !carry_off
                    && rec.entry_mode.get(&(f, i)) == Some(&5)
                    && ret_mode.is_some_and(|m| m != 5)
                    && let Some((g, _)) = cur.as_mut()
                {
                    g.tolerance = 1.0;
                }
                match (cur, rec_e) {
                    (Some((g, m)), Some((rg, rm))) => {
                        w.entries += 1;
                        let gs = g.bits() == rg.bits();
                        if gs {
                            w.entry_same += 1;
                        }
                        if m == rm {
                            w.entry_look_same += 1;
                        }
                        if !gs || m != rm {
                            let d = format!("ours {g:?} look {m}, the port's {rg:?} look {rm}");
                            w.first_entry.get_or_insert(format!("{f}: {d}"));
                            w.entry_diffs.push((f, d));
                        }
                        cur = rec_e;
                    }
                    _ => cur = rec_e,
                }
            }
            Seq::Call(ci) => {
                let c = &rec.calls[ci];
                if c.id != id || c.depth != 0 {
                    continue;
                }
                let Some((g, mode)) = cur.as_mut() else { continue };
                w.calls_run += 1;
                match &c.call {
                    Call::Goal { op, .. } => {
                        if skip_clear && matches!(op, GoalOp::Clear { .. }) {
                            continue;
                        }
                        *g = replay_goal(op, g).0;
                    }
                    Call::Look { op, look, before, draws, .. } => {
                        let mut l = *before;
                        l.mode = *mode as i8;
                        let mut d = Draws { v: draws, used: 0 };
                        match look_call(&mut l, k, *look, op, &mut d) {
                            Ok(_) => *mode = l.mode as i32,
                            Err(e) => {
                                *w.refused.entry(e).or_default() += 1;
                                *mode = before.mode as i32;
                            }
                        }
                    }
                }
            }
            Seq::After(ai) => {
                let a = &rec.after_state[ai];
                if a.id != id {
                    continue;
                }
                let Some((g, mode)) = cur.as_mut() else { continue };
                t_mode = a.mode;
                w.t_lines += 1;
                w.ours.insert((a.frame, id), (*g, *mode));
                if g.bits() == a.goal.bits() {
                    w.goal_same += 1;
                } else {
                    w.first_goal.get_or_insert(format!("{}: ours {g:?}, the port's {:?}", a.frame, a.goal));
                    *g = a.goal;
                }
                if *mode == a.look_mode {
                    w.look_same += 1;
                } else {
                    w.first_look.get_or_insert(format!("{}: ours {mode}, the port's {}", a.frame, a.look_mode));
                    *mode = a.look_mode;
                }
            }
            _ => {}
        }
    }
    w
}

/// Lane S17: func_00605770 (OnSetTargetVisible's and the stack's callout, OVL2 0x605770), held to its lines:
/// `PlayAiSound(sound, vol, AIE_NONE)` (the `B` line inside), then with `order` and the SEAL standing
/// (`GetStance(true)`: the last phase line's `st`, 0) `func_00571010(ai, func_00609530(0), 2, stand)` (the
/// `J` line inside) -- an AI anim made only when the alertness band reaches the priority's level (2), and
/// once made the AI's sound word set to it. Fed: func_00609530's anim (the J line's), func_00571150's answer
/// (whether the body took the anim), the clock in the sound's time.
#[derive(Clone, Debug, Default)]
pub struct CalloutReport {
    pub callouts: usize,
    /// the PlayAiSound inside as ours (the sound, the volume, no event)
    pub sound_same: usize,
    /// whether func_00571010 was called, ours from `order` and the stance
    pub order_same: usize,
    /// func_00571010's band test and its word: refused above the level, made sets m_sound
    pub made_same: usize,
    pub made: usize,
    pub first_diff: Option<String>,
}

pub fn callouts(log: &str, neg_stance_ignored: bool) -> CalloutReport {
    let mut r = CalloutReport::default();
    let mut frame = 0usize;
    // per SEAL: the lines since its last callout or phase line, and its last phase line's state
    let mut pending: std::collections::HashMap<u32, Vec<Vec<String>>> = Default::default();
    let mut st: std::collections::HashMap<u32, i32> = Default::default();
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("[sim] F ") {
            frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split_whitespace().collect();
        let (Some(id), Some(kind)) = (t.first().and_then(|x| x.parse::<u32>().ok()), t.get(1)) else {
            continue;
        };
        match *kind {
            "a" | "b" | "c" | "d" | "e" => {
                if let Some(v) = after_kw(&t, "st").and_then(|v| v.first()?.parse().ok()) {
                    st.insert(id, v);
                }
                pending.remove(&id);
            }
            "B" | "J" => pending.entry(id).or_default().push(t[1..].iter().map(|x| x.to_string()).collect()),
            "R" => {
                r.callouts += 1;
                let inner = pending.remove(&id).unwrap_or_default();
                let (order, sound, vol) = (t[2] == "1", t[3].to_string(), t[4].to_string());
                let b = inner.iter().find(|l| l[0] == "B");
                let j = inner.iter().find(|l| l[0] == "J");
                let mut why = None;
                if b.is_some_and(|b| b[1] == sound && b[2] == vol && b[3] == "-1") {
                    r.sound_same += 1;
                } else {
                    why.get_or_insert(format!("the sound: {b:?}"));
                }
                let standing = st.get(&id) == Some(&0) || neg_stance_ignored;
                if (order && standing) == j.is_some() {
                    r.order_same += 1;
                } else {
                    why.get_or_insert(format!("the order (stance {:?}): {j:?}", st.get(&id)));
                }
                if let Some(j) = j {
                    // J <anim> <pri> <stance> band <b> snd <s> <time> -> r <made> snd <s'> <time'> <pri word>
                    let band: i32 = j[5].parse().unwrap_or(99);
                    let pri = i64::from_str_radix(&j[2], 16).unwrap_or(-1);
                    let made = j[11] == "1";
                    let ok = if band > (pri & 0xff) as i32 {
                        !made && j[13] == j[7]
                    } else {
                        // made: the anim the word's; not made: func_00571150 forgets the sound (-1)
                        if made { j[13] == j[1] } else { j[13] == "-1" }
                    };
                    if made {
                        r.made += 1;
                    }
                    if ok && j[2] == "2" && j[3] == "0" {
                        r.made_same += 1;
                    } else {
                        why.get_or_insert(format!("func_00571010: {j:?}"));
                    }
                } else {
                    r.made_same += 1;
                }
                if let Some(w) = why {
                    r.first_diff.get_or_insert(format!("{frame} seal {id}: {w}"));
                }
            }
            _ => {}
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lane ai20: [`High`] against the whole calls on every short sequence of goal calls over kinds 0-6 (set,
    /// clear, the point and the direction): "above 4" answered as the full words' kind, every step.
    #[test]
    fn high_tracks_the_kind_above_4() {
        let ops: Vec<GoalOp> = (0..7)
            .flat_map(|k| {
                [
                    GoalOp::Pos { kind: k, pos: Some([1.0, 0.0, 0.0]), tolerance: 3.0, r: true },
                    GoalOp::Pos { kind: k, pos: None, tolerance: 3.0, r: true },
                    GoalOp::Dir { kind: k, dir: Some([0.0, 0.0, 1.0]), flat: false, fwd: [0.0, 1.0], dot: 0.0 },
                    GoalOp::Dir { kind: k, dir: None, flat: false, fwd: [0.0, 1.0], dot: 0.0 },
                    GoalOp::Clear { kind: k },
                ]
            })
            .collect();
        let n = ops.len();
        for a in 0..n {
            for b in 0..n {
                for c in 0..n {
                    let (mut g, mut h) = (Goal::default(), High::default());
                    for op in [&ops[a], &ops[b], &ops[c]] {
                        g = replay_goal(op, &g).0;
                        h.call(op);
                        assert_eq!(h.above4(), g.kind > 4, "{:?} {:?} {:?}: {g:?} {h:?}", ops[a], ops[b], ops[c]);
                    }
                }
            }
        }
    }
}
