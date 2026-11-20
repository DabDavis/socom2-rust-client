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
}

/// ParseTeams: an array of team numbers into a mask; a number outside 0-31 is the mask itself.
fn parse_teams(v: Option<&Value>) -> u32 {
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

/// The draws ftsCreateSeal makes for each SEAL (rec25a's callers, the port's binary: CSealCtrl::
/// SetDefaultLookParams' Rfloat twice and its SetScanTimer, SEAL_AI_PARAMS' CAiTrigger::SetTimes twice,
/// CBlink's constructor): drawn here in their place, their values not used (the AI's timers and the blink
/// are not made here).
pub const CREATE_SEAL_DRAWS: usize = 6;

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
                for _ in 0..CREATE_SEAL_DRAWS {
                    rand.rand();
                }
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
                }));
            }
            2 => out.push(Outcome::Vehicle(index)),
            _ => out.push(Outcome::NoType(index)),
        }
    }
    out
}
