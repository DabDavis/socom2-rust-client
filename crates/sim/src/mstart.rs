//! The mission's start without a record (lane pworld): CMission::LoadVehicles' SEALs (fts_player.cpp, OVL1
//! 0x2B2E50 in r0004's map) -- the mission's vehicles.rdr read as CVehicleRdr::Open / CVehicleRdrEntry::Load
//! (zchar/vehicle_rdr.cpp), each entry LoadVehicle'd in order: `Randomize(false)` (a start, and a respawn
//! start, drawn with newlib's rand when there are more than one), the mission's filter (func_002B2D20), the
//! start's AI-map name to its cell (CAiMaps::GetLocation(name)), the cell's centre, the direction's quaternion
//! (CAiMap::GetDirQuat, reversed) -- TeleportTo's place and turn.
//!
//! Not written (said, not guessed): CVehicle::Spawn (an entry of kind 2, a vehicle: none on the SP maps read
//! so far), the copies for more than one player (PlaceCopies: offline single player has one), the turrets
//! (CTurret::LoadTurrets), the debug filter's name. The mission's filter word (`m_vehicleFilter`) is the
//! caller's (single player offline: 0).

use crate::aimap::AiMaps;
use crate::body::Quat;
use gamez::rdr::{self, Value};

/// A start (`startvec`'s item): the AI map's name and the direction.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub name: Vec<u8>,
    pub dir: i32,
}

/// A vehicles.rdr entry (CVehicleRdrEntry::Load).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub display: Vec<u8>,
    /// The character type's name (`character`) or the vehicle's (`vehicle`): `m_character`, and its kind
    /// (1 a character, 2 a vehicle; 0 none).
    pub character: Vec<u8>,
    pub kind: u8,
    pub teams: u32,
    pub debug: bool,
    pub disabled: bool,
    pub nofade: bool,
    pub noshoot: bool,
    pub recycle: bool,
    pub nosnooze: bool,
    pub start: Vec<Start>,
    pub respawn: Vec<Start>,
    /// `m_aiParams`: the entry's `ai_params` over the defaults (CSealCtrlAi's before InitAiBrain's Merge)
    pub ai_params: gamez::chars::AiParams,
}

/// ParseTeams: an array of team numbers into a mask; a number outside 0-31 is the mask itself.
pub fn parse_teams(v: Option<&Value>) -> u32 {
    let Some(v) = v.filter(|v| v.is_array()) else { return 0 };
    let mut mask = 0u32;
    for it in v.items() {
        let t = it.int();
        if !(0..=31).contains(&t) {
            mask = t as u32;
            break;
        }
        mask |= 1 << t;
    }
    mask
}

/// startvec::Load: up to four (name, dir) items (`_saturate` the count; every item read).
fn starts(v: Option<&Value>) -> Vec<Start> {
    let Some(v) = v.filter(|v| v.is_array()) else { return vec![] };
    v.items()
        .iter()
        .take(4)
        .map(|e| Start {
            name: e.item(0).and_then(|x| x.string()).map(|s| s[..s.len().min(15)].to_vec()).unwrap_or_default(),
            dir: e.item(1).map_or(0, |x| x.int()),
        })
        .collect()
}

/// CVehicleRdr::Open over the file's tree: its first item's entries.
pub fn read_vehicles(r: &Value) -> Vec<Entry> {
    let Some(list) = r.item(0) else { return vec![] };
    list.items()
        .iter()
        .map(|e| {
            let s = |t: &[u8]| rdr::find_string(e, t).flatten().map(|x| x.to_vec()).unwrap_or_default();
            let b = |t: &[u8]| rdr::find_bool(e, t).unwrap_or(false);
            let mut character = vec![];
            let mut kind = 0;
            for (i, t) in [&b"character"[..], b"vehicle"].iter().enumerate() {
                if let Some(c) = rdr::find_string(e, t).flatten() {
                    character = c.to_vec();
                    kind = i as u8 + 1;
                    break;
                }
            }
            Entry {
                name: s(b"name"),
                display: s(b"display"),
                character,
                kind,
                teams: parse_teams(rdr::findtag(e, b"team").and_then(|f| f.value())),
                debug: b(b"debug"),
                disabled: b(b"disabled"),
                nofade: b(b"nofade"),
                noshoot: b(b"noshoot"),
                recycle: b(b"recycle"),
                nosnooze: b(b"nosnooze"),
                start: starts(rdr::findtag(e, b"setup").and_then(|f| f.value())),
                respawn: starts(rdr::findtag(e, b"respawn_setup").and_then(|f| f.value())),
                ai_params: {
                    let mut p = gamez::chars::AiParams::default();
                    p.parse(rdr::findtag(e, b"ai_params").and_then(|f| f.value()));
                    p
                },
            }
        })
        .collect()
}

/// The game's draws (newlib's rand).
pub trait Rand {
    fn rand(&mut self) -> i32;
    /// Told before each of Randomize's draws (a record test marks them).
    fn randomize(&mut self) {}
}

impl Rand for crate::ai::Lcg {
    fn rand(&mut self) -> i32 {
        crate::ai::Lcg::rand(self)
    }
}

/// A SEAL LoadVehicle made.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The entry's index in the file (`m_vehicle_index`) and name.
    pub index: usize,
    pub name: Vec<u8>,
    pub character: Vec<u8>,
    pub player: bool,
    pub start: usize,
    pub respawn: usize,
    /// TeleportTo's place and quaternion (the cell's centre and the direction's turn; zero and the unit when
    /// the start's name is no AI map's).
    pub pos: [f32; 3],
    pub quat: [f32; 4],
    pub teams: u32,
    /// The making's draws, in order ([`made`] turns them into values).
    pub draws: Vec<i32>,
}

/// What LoadVehicles did with each entry.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Placed(Placed),
    /// Recycled (put on the spawners' list: no Randomize).
    Spawner(usize),
    /// Randomized, then refused by the mission's filter (func_002B2D20).
    Filtered(usize),
    /// CVehicle::Spawn (kind 2): not written.
    Vehicle(usize),
    /// No type of the name, or of no kind.
    NoType(usize),
}

/// CQuat::MakeYRot.
fn y_rot(a: f32) -> Quat {
    let half = 0.5 * a;
    Quat([0.0, half.sin(), 0.0, half.cos()])
}

/// CAiMap::GetDirQuat(dir, q, true): the direction's turn, then turned half round and normalised.
pub fn dir_quat(dir: i32) -> [f32; 4] {
    let a = match dir {
        0 => 3.14159274,
        1 => 2.3561945,
        2 => 1.57079637,
        3 => 0.785398185,
        4 => 0.0,
        5 => 5.49778748,
        6 => 4.71238899,
        7 => 3.92699099,
        _ => 3.14159274,
    };
    let q = y_rot(a);
    q.mul(&y_rot(3.14159274)).normalize().0
}

/// RandomIndex(max): 0 for 0, else rand() % (max + 1).
fn random_index(r: &mut dyn Rand, max: usize) -> usize {
    if max == 0 {
        0
    } else {
        r.randomize();
        (r.rand() % (max as i32 + 1)) as usize
    }
}

/// The draws LoadVehicle makes for a SEAL after its place (lane pworld7, settled on rec25a's and pw2a's callers
/// in the port's binary, symbolised): ftsCreateSeal's -- CSealCtrl's constructor's `ClearLook(AIL_ALL)` (the look
/// type the heap's, not LOOK_DIRR: `changed`) into SetDefaultLookParams(AIL_NORMAL, true): `m_look_timer =
/// Rfloat(1, 3)` (drawn, then overwritten by CAiTimer::infinite) and SetScanTimer(Rfloat(4, 7)) (CAiTimer::
/// Period); an AI's SEAL_AI_PARAMS constructor: CAiTrigger::SetTimes(Rfloat(0.5, 1.2), Rfloat(0.1, 0.5)) (the up
/// time, then the cycle); CZSealBody's CBlink: `2 + 6 r` -- then, for an AI only, LoadVehicle's own
/// `InitAiBrain()` (fts_player.cpp): its `ClearLook(AIL_ALL)` with the look already LOOK_DIRR, so
/// SetDefaultLookParams(AIL_NORMAL, false): the look timer's Rfloat(1, 3) alone. The player: 3; an AI: 6. (Lane
/// pworld6 read the sixth as a second Rfloat before the scan timer: it is the brain's, after the SEAL's `[ai] o`
/// line.) The turrets' four CAiTrigger draws before the first SEAL are CTurret's / CTurretDef's, not a SEAL's.
pub const PLAYER_DRAWS: usize = 3;
pub const AI_DRAWS: usize = 6;

/// What a SEAL's making drew ([`PLAYER_DRAWS`] / [`AI_DRAWS`]), computed (lane pworld7).
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The look after CSealCtrl's constructor (and, for an AI, CSealCtrlAi's `m_scan_limits = 60 degrees`):
    /// `pad` and `mdir` are the heap's (left 0); `flags` the constructor's ClearLook's 0x86 -- the records show 0
    /// for every AI by InitAiBrain, written by something between not found (the brain takes the caller's).
    pub look: crate::goal::Look,
    /// The look timer's drawn Rfloat(1, 3) at the constructor (stored, then overwritten by infinite).
    pub look_drawn: f32,
    /// SEAL_AI_PARAMS' trigger (an AI's).
    pub trigger: Option<crate::airand::Trigger>,
    /// CBlink's `m_nextT`.
    pub blink: f32,
    /// The look after InitAiBrain's ClearLook (an AI's), from `look` with the record's or the caller's
    /// heap words in place; `None` for the player.
    pub brain: Option<crate::goal::Look>,
}

/// The draws a placed SEAL's making took (`p.draws`) turned into its values. `heap`: the look's words the
/// constructors leave to the heap or set elsewhere (flags, pad, mdir) before InitAiBrain's ClearLook.
pub fn made(p: &Placed, k: &crate::goal::LookConsts, heap: Option<(u32, u16, [f32; 3])>) -> Result<Made, &'static str> {
    use crate::goal::{Draws, Look, LookOp, LOOK_DIRR};
    struct S<'a>(&'a [i32], usize);
    impl crate::airand::Rand for S<'_> {
        fn rand(&mut self) -> i32 {
            let v = self.0.get(self.1).copied().unwrap_or(0);
            self.1 += 1;
            v
        }
    }
    let need = if p.player { PLAYER_DRAWS } else { AI_DRAWS };
    if p.draws.len() != need {
        return Err("the making's draws not all made");
    }
    // CSealCtrl's constructor: m_scan_limits 20 degrees, then ClearLook(AIL_ALL) on a look whose type is the heap's
    let mut look = Look { scan_limits: 0.349_065_84, kind: 0xaf, ..Default::default() };
    let mut d = Draws { v: &p.draws, used: 0 };
    let drawn = 1.0 + 2.0 * (4.656_613e-10f32 * p.draws[0] as f32);
    crate::goal::look_call(&mut look, k, -1, &LookOp::Clear, &mut d)?;
    debug_assert_eq!(look.kind, LOOK_DIRR);
    let mut trigger = None;
    if !p.player {
        look.scan_limits = 1.047_197_6;
        let mut s = S(&p.draws[d.used..d.used + 2], 0);
        trigger = Some(crate::airand::Trigger::ai_params(&mut s));
        d.used += 2;
    }
    let blink = 2.0f32 + 6.0f32 * (4.656_613e-10f32 * d.next()? as f32);
    let brain = if p.player {
        None
    } else {
        let mut b = look;
        if let Some((flags, pad, mdir)) = heap {
            b.flags = flags;
            b.pad = pad;
            b.mdir = mdir;
        }
        crate::goal::look_call(&mut b, k, -1, &LookOp::Clear, &mut d)?;
        Some(b)
    };
    Ok(Made { look, look_drawn: drawn, trigger, blink, brain })
}

/// The mission's LoadVehicles (offline, single player, no turrets): every entry in order. `filter` is
/// `m_vehicleFilter`; `known` answers whether a character type of the name exists (GetByNameMod).
pub fn load_vehicles(entries: &[Entry], aimaps: &AiMaps, filter: u32, rand: &mut dyn Rand, known: &dyn Fn(&[u8]) -> bool) -> Vec<Outcome> {
    let mut out = vec![];
    let mut first_teams = 0u32;
    // func_002B2D20: the first entry's teams kept, the others tested against them by the filter's bits
    let mut takes = |e: &Entry, first: bool| -> bool {
        if e.disabled && !first {
            return false;
        }
        if first {
            first_teams = e.teams;
            return true;
        }
        if filter & 1 != 0 {
            return false;
        }
        let mut ok = true;
        if filter & 2 != 0 {
            ok = e.teams & first_teams == 0;
        }
        if ok && filter & 4 != 0 {
            ok = e.teams & first_teams != 0;
        }
        if ok && filter & 0x28 != 0 {
            ok = e.teams & 8 == 0;
        }
        if ok && filter & 0x18 != 0 {
            ok = e.teams & 4 == 0;
        }
        ok
    };
    for (index, e) in entries.iter().enumerate() {
        let first = index == 0;
        if e.recycle && takes(e, first) {
            out.push(Outcome::Spawner(index));
            continue;
        }
        match e.kind {
            1 => {
                // LoadVehicle: Randomize(false) first, whatever the filter says
                let start = if e.start.is_empty() { 0 } else { random_index(rand, e.start.len() - 1) };
                let respawn = if e.respawn.is_empty() { 0 } else { random_index(rand, e.respawn.len() - 1) };
                if !takes(e, first) {
                    out.push(Outcome::Filtered(index));
                    continue;
                }
                if !known(&e.character) {
                    out.push(Outcome::NoType(index));
                    continue;
                }
                let (mut pos, mut quat) = ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
                if let Some(s) = e.start.get(start)
                    && let Some(loc) = aimaps.location_named(&s.name)
                {
                    if let Some(c) = aimaps.cell_center(loc) {
                        pos = c;
                    }
                    quat = dir_quat(s.dir);
                }
                let draws = (0..if first { PLAYER_DRAWS } else { AI_DRAWS }).map(|_| rand.rand()).collect();
                let teams = if first { e.teams | 0x400_0000 } else { e.teams };
                out.push(Outcome::Placed(Placed {
                    index,
                    name: e.name.clone(),
                    character: e.character.clone(),
                    player: first,
                    start,
                    respawn,
                    pos,
                    quat,
                    teams,
                    draws,
                }));
            }
            2 => out.push(Outcome::Vehicle(index)),
            _ => out.push(Outcome::NoType(index)),
        }
    }
    out
}
