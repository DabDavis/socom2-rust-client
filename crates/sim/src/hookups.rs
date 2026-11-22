//! Lane pworld12: the world's turrets and vehicles as the mission's load makes them, for the team valves
//! (CMission::RefreshTeamValves counts every live entity on each bit of its team mask).
//!
//! - CTurret::Init / CVehicle::Init (veh_turret.cpp, veh_vehicle.cpp; CMission::Open): `ai_turrets.rdr`'s "TURRET"
//!   and `ai_vehicles.rdr`'s "VEHICLE" lists, (name, value) pairs; each definition's TEAM (an array: ParseTeams).
//! - CTurret::LoadTurrets / CVehicle::LoadVehicles (CMission::LoadVehicles: the turrets first, offline -- no turret
//!   yet -- then the vehicles): ScanFor...DefinitionHookups over each landmark, then the world: a cell (type 10) or a
//!   nameless node stops; the first definition whose name prefixes the node's (strncmp over the definition's
//!   length, definitions in file order) makes one entity there and stops the descent; else the children.
//! - CTurret::Init: SetTeamMask(the definition's), JoinTeam(27); CVehicle::Init: the definition's, JoinTeam(26).
//!   Both made alive (CEntity's m_isAlive as created: SetActive alone clears it).
//! - The limits `data_003E0800` / `data_003E0860` (turrets, vehicles made at most): the r0001 image's -1 (none).

use gamez::node::{Kind, Node};
use gamez::rdr::{self, Value};

/// A definition: its name and team mask.
#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    pub name: Vec<u8>,
    pub team: u32,
}

/// CTurretDefVector::Init / CVehicleDefVector::Init: the `list` tag's pairs (Count / 2), each's name and TEAM.
pub fn defs(file: &Value, list: &[u8]) -> Vec<Def> {
    let Some(l) = rdr::findtag(file, list).and_then(|f| f.value()) else {
        return vec![];
    };
    let n = l.count() / 2;
    (0..n)
        .map(|i| {
            let name = l.item(2 * i).and_then(|v| v.string()).unwrap_or_default().to_vec();
            let team = l
                .item(2 * i + 1)
                .map_or(0, |v| crate::mstart::parse_teams(rdr::findtag(v, b"TEAM").and_then(|f| f.value())));
            Def { name, team }
        })
        .collect()
}

/// PrefixMatch: the first definition with a name whose bytes start the node's.
pub fn prefix_match<'a>(defs: &'a [Def], name: &[u8]) -> Option<&'a Def> {
    if name.is_empty() {
        return None;
    }
    defs.iter().find(|d| !d.name.is_empty() && name.starts_with(&d.name))
}

/// ScanFor...DefinitionHookups (recursive): each hookup's node name and definition, in the making order.
pub fn scan<'a>(node: &Node, defs: &'a [Def], out: &mut Vec<(Vec<u8>, &'a Def)>) {
    if defs.is_empty() || node.kind == Kind::Cell || node.name.is_empty() {
        return;
    }
    if let Some(d) = prefix_match(defs, &node.name) {
        out.push((node.name.clone(), d));
    } else {
        for c in &node.children {
            scan(c, defs, out);
        }
    }
}

/// The entities the load makes, in order: LoadTurrets' (team | 1 << 27), then LoadVehicles' (team | 1 << 26). Each:
/// (node name, team mask, turret).
pub fn load(landmarks: &[Node], world: &Node, turrets: &[Def], vehicles: &[Def]) -> Vec<(Vec<u8>, u32, bool)> {
    let mut out = vec![];
    for (defs, bit, turret) in [(turrets, 27, true), (vehicles, 26, false)] {
        let mut hk = vec![];
        for l in landmarks {
            scan(l, defs, &mut hk);
        }
        scan(world, defs, &mut hk);
        out.extend(hk.into_iter().map(|(n, d)| (n, d.team | 1 << bit, turret)));
    }
    out
}
