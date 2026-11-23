//! The follow state as the AI controller reads it (lane S12): `CAiSFollow::Tick`'s step machine and
//! its two flags, the dispatch that turns them into the frame's move (`func_005FAE70`, CSealCtrlAi::PreTick's
//! in mode 6), `CSealCtrlAi::CreepTick`'s stop with no goal, and the speed factor (`func_00570F90`) --
//! written from the decomp (`ai/seal_aifollow.cpp`, `gamez/zseal/seal_ai.cpp`) and held to the port's
//! `[ai] <id> F` / `f` / `s` lines (socom-port lane S12, PLAT_AI_TRACE=1).
//!
//! The Tick is written from its goal point on: the goal (`m_f8`: func_005FD790's cell beside the master's
//! snake path, or the formation's offset ahead of the master) is the record's, as are the planner's answers
//! (SetRoute's path, RebuildLegs, ExtendPath) and the AI-map line test (CanTravelLine) -- where a step
//! needs one of those the step is refused, never guessed.

use crate::aimap::Loc;
use crate::record::hexf;

/// One `[ai] <id> F` line: CAiSFollow::Tick on its return.
#[derive(Clone, Debug, Default)]
pub struct FollowLine {
    pub step_in: u32,
    pub step_out: u32,
    pub ret: i32,
    /// m_75 m_76 m_78 m_79 m_7a m_7c m_7d
    pub fl: [u8; 7],
    pub m6c: u32,
    pub off: [i32; 2],
    pub m64: f32,
    pub m68: f32,
    pub m80: f32,
    pub m84: f32,
    pub c4: i32,
    pub master: u32,
    pub mpos: [f32; 3],
    pub mvel: [f32; 3],
    pub mspeed: f32,
    pub fdir: [f32; 3],
    pub mloc: u32,
    pub spos: [f32; 3],
    pub sspeed: f32,
    pub to_master: [f32; 3],
    pub dist_master: f32,
    pub goal_loc: u32,
    pub goal: [f32; 3],
    pub dist_goal: f32,
    /// the master's snake path: m_state, points, m_length, m_snake_len
    pub snake: Option<(i32, u32, f32, u32)>,
    /// the follower's path on return: m_state, m_status, points, m_flags, the first point's loc, m_length
    pub path: (i32, i32, u32, u32, u32, f32),
}

impl FollowLine {
    pub fn creep(&self) -> bool {
        self.fl[5] != 0
    }
    pub fn hold(&self) -> bool {
        self.fl[6] != 0
    }
}

/// `[ai] <id> F ...` after the id and kind.
pub fn parse_f(t: &[&str]) -> Option<FollowLine> {
    let at = |k: &str| t.iter().position(|x| *x == k).map(|i| &t[i + 1..]);
    let int = |s: &str| s.parse::<i64>().ok();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    let f3 = |v: &[&str], i: usize| Some([hexf(v.get(i)?)?, hexf(v.get(i + 1)?)?, hexf(v.get(i + 2)?)?]);
    let fl = at("fl")?;
    let off = at("off")?;
    let w = at("w")?;
    let m = at("m")?;
    let s = at("s")?;
    let g = at("g")?;
    let sn = at("snake")?;
    let p = at("path")?;
    let mut flags = [0u8; 7];
    for (i, f) in flags.iter_mut().enumerate() {
        *f = int(fl.get(i)?)? as u8;
    }
    Some(FollowLine {
        step_in: int(t.first()?)? as u32,
        step_out: int(t.get(1)?)? as u32,
        ret: int(t.get(2)?)? as i32,
        fl: flags,
        m6c: hex(fl.get(7)?)?,
        off: [int(off.first()?)? as i32, int(off.get(1)?)? as i32],
        m64: hexf(off.get(2)?)?,
        m68: hexf(off.get(3)?)?,
        m80: hexf(w.first()?)?,
        m84: hexf(w.get(1)?)?,
        c4: int(w.get(2)?)? as i32,
        master: int(m.first()?)? as u32,
        mpos: f3(m, 1)?,
        mvel: f3(m, 4)?,
        mspeed: hexf(m.get(7)?)?,
        fdir: f3(m, 8)?,
        mloc: hex(m.get(11)?)?,
        spos: f3(s, 0)?,
        sspeed: hexf(s.get(3)?)?,
        to_master: f3(s, 4)?,
        dist_master: hexf(s.get(7)?)?,
        goal_loc: hex(g.first()?)?,
        goal: f3(g, 1)?,
        dist_goal: hexf(g.get(4)?)?,
        snake: if sn.first() == Some(&"-") {
            None
        } else {
            Some((
                int(sn.first()?)? as i32,
                int(sn.get(1)?)? as u32,
                hexf(sn.get(2)?)?,
                int(sn.get(3)?)? as u32,
            ))
        },
        path: (
            int(p.first()?)? as i32,
            int(p.get(1)?)? as i32,
            int(p.get(2)?)? as u32,
            hex(p.get(3)?)?,
            hex(p.get(4)?)?,
            hexf(p.get(5)?)?,
        ),
    })
}

/// The follow's tunings (OVL2 data, r0001).
#[derive(Clone, Debug)]
pub struct Consts {
    /// data_00650CA0: close within this times the range m_68
    pub close_k: f32,
    /// data_00650CA8: a free Navy SEAL near within this
    pub near: f32,
    /// data_00650CF8: the throttle the master's within this times m_68
    pub thr_k: f32,
    /// data_00650D00: the master's speed's scale for GetThrottleFromSpeed
    pub speed_k: f32,
    /// data_00650D08 / data_00650D10: the follow throttle's floor (with the master's speed) and cap
    pub thr_lo: f32,
    pub thr_hi: f32,
    /// data_00650020: the speed factor's floor (func_00570F90)
    pub speed_lo: f32,
}

impl Consts {
    pub fn new(zsealetc: &overlay::Overlay) -> Option<Consts> {
        let one = |va: u32| -> Option<f32> {
            let b = zsealetc.at(va, 4)?;
            Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        Some(Consts {
            close_k: one(0x0065_0CA0)?,
            near: one(0x0065_0CA8)?,
            thr_k: one(0x0065_0CF8)?,
            speed_k: one(0x0065_0D00)?,
            thr_lo: one(0x0065_0D08)?,
            thr_hi: one(0x0065_0D10)?,
            speed_lo: one(0x0065_0020)?,
        })
    }
}

fn saturate(v: f32, lo: f32, hi: f32) -> f32 {
    if v > hi {
        hi
    } else if v < lo {
        lo
    } else {
        v
    }
}

/// `CPnt3D::Normalize`'s length: the vector's magnitude (sqrtf of the sum of squares, in that order).
pub fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// `func_00570F90`: the AI's speed factor -- `m_768` and `m_speed` set to `t`, the speed held within the
/// floor and 1 (0.12 with the gate func_005609F0(ai, 1): a weapon's, not written -- the caller says).
pub fn speed_factor(c: &Consts, t: f32, slow: bool) -> f32 {
    let hi = if slow { f32::from_bits(0x3DF5_C28F) } else { 1.0 };
    saturate(t, c.speed_lo, hi)
}

/// What the follow's step machine decided (Tick from the goal point on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub step: u32,
    pub creep: bool,
    pub hold: bool,
}

/// The step machine of `CAiSFollow::Tick` from its goal point on, for the steps that need neither the
/// planner nor the AI map: 3 (walking the path: `m_7d`), 4 (the master not the player), 7 and 8 (the
/// wait: `m_7c`). `close` from the goal's distance (`m_114 <= 1.25 * m_68`). The start (m_76 still set:
/// the follower creeps in Tick itself) gives neither flag. Refused: the master's snake path or the
/// follower's path asked of the planner (steps 0 and 2), step 3's line test and extension, the hide
/// steps' cell search (4 with the player, 5), HideCheck's turn-back.
pub fn step_machine(c: &Consts, f: &FollowLine, master_is_player: bool, timer_ok: bool) -> Result<Step, &'static str> {
    let _ = timer_ok;
    if f.master == 0 {
        return Err("no master (CheckMaster)");
    }
    if f.fl[1] != 0 {
        // !started: GetDuckStance, the stance, CreepTick in Tick; neither flag
        return Ok(Step {
            step: f.step_in,
            creep: false,
            hold: false,
        });
    }
    let close = f.dist_goal <= c.close_k * f.m68;
    let hiding = matches!(f.step_in, 4..=7);
    if hiding && !close {
        return Err("HideCheck's turn-back (the cells at 0xC0 and 0xC8)");
    }
    match f.step_in {
        3 => {
            // the path's points as Tick found them: on return the count is the same unless step 0 was taken
            if f.path.2 == 0 {
                return Ok(Step {
                    step: if close { 4 } else { 0 },
                    creep: false,
                    hold: false,
                });
            }
            // m_7d set whenever the path holds points; the step's own changes need CanTravelLine,
            // ExtendPath and the cell distances against the path's first point (the record's step taken)
            Ok(Step {
                step: f.step_out,
                creep: false,
                hold: true,
            })
        }
        4 => {
            if master_is_player {
                return Err("step 4 with the player (func_00559580's hide cell)");
            }
            Ok(Step {
                step: 7,
                creep: false,
                hold: false,
            })
        }
        7 | 8 => {
            let mut step = f.step_in;
            // m_80 run down by the frame: 0 reached -> step 0 (the record's m_80 is after it)
            if f.step_out == 0 && f.m80 == 0.0 {
                step = 0;
            }
            Ok(Step {
                step,
                creep: true,
                hold: false,
            })
        }
        0 | 2 => Err("the planner (steps 0 and 2: SetRoute, IsIdle, RebuildLegs)"),
        5 => Err("step 5 (the hide cell's walk)"),
        _ => Err("an unknown step"),
    }
}

/// What `func_005FAE70` makes of the follow's flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// CSealCtrlAi::CreepTick(dT, walk)
    Creep { walk: bool },
    /// PathFollowTick, the flag bit 2 cleared
    PathFollow,
    /// the hide look set, then CreepTick(dT, false)
    HideCreep,
    /// StopThrottles(false)
    Stop,
    /// no follow on the stack: RestoreAiMode
    Restore,
}

/// `func_005FAE70` (OVL2, CSealCtrlAi::PreTick's in mode 6): with the follow on top, m_7c creeps (walking
/// only toward a goal point the master sees), m_7d follows the path while the master sees the follower
/// (else the hide look and a creep, else the throttles stopped), neither creeps without walking.
/// `master_sees` is MasterSees (func_005FD150's sight test when the master is the player offline, not
/// written: None refuses); SetHideLook's answer likewise.
pub fn dispatch(
    has: bool,
    creep: bool,
    hold: bool,
    goal_pos_valid: bool,
    master_sees: Option<bool>,
    hide_look: Option<bool>,
) -> Result<Move, &'static str> {
    if !has {
        return Ok(Move::Restore);
    }
    if creep {
        if !goal_pos_valid {
            return Ok(Move::Creep { walk: false });
        }
        return Ok(Move::Creep {
            walk: master_sees.ok_or("MasterSees (func_005FD150)")?,
        });
    }
    if hold {
        if master_sees.ok_or("MasterSees (func_005FD150)")? {
            return Ok(Move::PathFollow);
        }
        return Ok(if hide_look.ok_or("SetHideLook")? {
            Move::HideCreep
        } else {
            Move::Stop
        });
    }
    Ok(Move::Creep { walk: false })
}

/// AI_LOOK's AIL_NORMAL
pub const AIL_NORMAL: i32 = 0;

/// Lane S25: `CAiSFollow::SetHideLook` (OVL2 0x5FDAD0) -- the follower's hide look, set once (the follow's
/// m_6c bit 1 then set): with it set already, true; else only while the look mode allows AIL_NORMAL
/// (LookAllowed: no look of a higher mode holds), and then each arm's setter answers: the escortee's
/// (team bit 0x20000) SetLookDirW(AIL_NORMAL, m_e8, exact) and a player master's SetLookDirW(AIL_NORMAL, the
/// map direction func_00559580 gives) both pass the same mode test, so true; an AI master's -- its top state a
/// HOLD with flag bit 5, active, the look at the hold's point (SetLookPosW(AIL_CORPSE), whose distance test
/// reads the hold) -- refused, as is any other (false). `look_mode` the controller's m_look_mode as StateTick
/// left it; `team` the SEAL's (the gate's); `master_ai` whether the master is driven by an AI.
pub fn hide_look(m6c: u32, look_mode: i32, team: u32, master_ai: bool) -> Result<bool, &'static str> {
    if m6c & 2 != 0 {
        return Ok(true);
    }
    if !(AIL_NORMAL >= look_mode) {
        return Ok(false);
    }
    if team & 0x20000 != 0 || !master_ai {
        return Ok(true);
    }
    Err("SetHideLook toward an AI master's hold (its state not traced)")
}

/// Lane aibody18: SetHideLook's write on a player master's follower, on the controller's carried look words
/// (`crate::goal::Look`): `SetLookDirW(AIL_NORMAL, dir)` -- the map direction func_00559580 gave -- (its
/// SetDefaultLookParams draws when the look's kind changes, on `d`), then on true `ModifyLookFlags(5, 0)`. The
/// caller asks LookAllowed(AIL_NORMAL) first (`AIL_NORMAL >= look.mode`) and sets the follow's m_6c bit 1 on true.
/// Held by tests/follow_look_record.rs (each Navy SEAL's `l D 0` + `l M -2 5 0` pair of the meets).
pub fn hide_look_set(l: &mut crate::goal::Look, k: &crate::goal::LookConsts, dir: u32, d: &mut dyn crate::goal::DrawSrc) -> Result<bool, &'static str> {
    use crate::goal::LookOp;
    let set = crate::goal::look_call(l, k, AIL_NORMAL, &LookOp::DirMap { dir }, d)?;
    if set {
        crate::goal::look_call(l, k, -1, &LookOp::Modify { set: 5, clear: 0 }, d)?;
    }
    Ok(set)
}

/// `CSealCtrlAi::CreepTick`'s entry: with neither goal valid the throttles are stopped (StopThrottles(false):
/// the goals and the throttles 0) and nothing else runs.
pub fn creep_stops(goal_pos_valid: bool, goal_dir_valid: bool) -> bool {
    !(goal_pos_valid || goal_dir_valid)
}

/// The cells' x and y distances summed (FollowCellDist).
pub fn cell_dist(a: u32, b: u32) -> u32 {
    let (a, b) = (Loc::from_word(a), Loc::from_word(b));
    a.x.abs_diff(b.x) + a.y.abs_diff(b.y)
}
