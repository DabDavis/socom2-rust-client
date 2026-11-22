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
    /// lane sense4: CTurretDef's PARTS (up to three node names: the yaw joint, the pitch joint, the fire point)
    pub parts: Vec<Vec<u8>>,
    /// lane sense4: the definition's `ai_params` (AI_PARAMS::Parse over CTurretDef's constructor's)
    pub ai_params: gamez::chars::AiParams,
    /// lane sense4: CTurretDef's m_flags bits 2 (the constructor's, cleared by `MANUAL`) and 0x10 (`AUTOSCAN`)
    pub manual: bool,
    pub autoscan: bool,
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
            let parts = l
                .item(2 * i + 1)
                .and_then(|v| rdr::findtag(v, b"PARTS").and_then(|f| f.value()))
                .map(|p| (0..p.count().min(3)).map(|k| p.item(k).and_then(|x| x.string()).unwrap_or_default().to_vec()).collect())
                .unwrap_or_default();
            // CTurretDef's constructor: accuracy 0.8, visual_range 1000, target_discipline 0.996195 over AI_PARAMS'
            let mut ai_params =
                gamez::chars::AiParams { accuracy: 0.8, visual_range: 1000.0, target_discipline: 0.996195, ..Default::default() };
            ai_params.parse(l.item(2 * i + 1).and_then(|v| rdr::findtag(v, b"ai_params").and_then(|f| f.value())));
            let has = |t: &[u8]| l.item(2 * i + 1).and_then(|v| rdr::findtag(v, t)).is_some();
            Def { name, team, parts, ai_params, manual: has(b"MANUAL"), autoscan: has(b"AUTOSCAN") }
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

/// CNode::FindChild(name, deep): the children first (exact names), then each child's subtree; the path of nodes from
/// `node`'s child down to the one found.
fn find_child<'a>(node: &'a Node, name: &[u8], path: &mut Vec<&'a Node>) -> bool {
    if let Some(c) = node.children.iter().find(|c| c.name == name) {
        path.push(c);
        return true;
    }
    for c in &node.children {
        path.push(c);
        if find_child(c, name, path) {
            return true;
        }
        path.pop();
    }
    false
}

/// BuildMTW over a chain of nodes (the world's child first): leaf first, `m = node * m` from the unit matrix.
fn build_mtw(chain: &[&Node]) -> pkt::vu0::M44 {
    let mut m = pkt::vu0::IDENTITY;
    for n in chain.iter().rev() {
        m = pkt::vu0::mul(&n.matrix(), &m);
    }
    m
}

/// Lane sense4: a turret as the target lists read it: its hookup node's name, m_posW and m_max_target_range_sq.
#[derive(Clone, Debug, PartialEq)]
pub struct TurretEnt {
    pub name: Vec<u8>,
    pub team: u32,
    pub pos: Option<[f32; 3]>,
    pub max_range_sq: f32,
    /// SensorPerceivable's TurretSensed: m_flags bit 2 and not 0x10 (CTurret::Init copies the definition's word;
    /// nothing at run time writes those two bits)
    pub sensed: bool,
}

fn scan_places<'a>(node: &'a Node, defs: &[Def], chain: &mut Vec<&'a Node>, out: &mut Vec<TurretEnt>) {
    if defs.is_empty() || node.kind == Kind::Cell || node.name.is_empty() {
        return;
    }
    if let Some(d) = prefix_match(defs, &node.name) {
        // CTurret::Init: m_yawNode = FindChild(PARTS[0], true), m_288 = FindChild(PARTS[2], true) (the pitch joint's
        // when missing and AUTOSCAN -- not read: such a turret is refused); SampleDynamics (both found): m_300 =
        // BuildMTW of the yaw node's PARENT; UpdatePosW: m_posW = m_300's translation
        let mut path = vec![];
        let yaw = d.parts.first().is_some_and(|n| !n.is_empty() && find_child(node, n, &mut path));
        let fire = d.parts.get(2).is_some_and(|n| !n.is_empty() && find_child(node, n, &mut vec![]));
        let pos = (yaw && fire).then(|| {
            let mut c = chain.clone();
            c.push(node);
            c.extend(path[..path.len() - 1].iter().copied());
            let m = build_mtw(&c);
            [m[12], m[13], m[14]]
        });
        let r = d.ai_params.visual_range;
        out.push(TurretEnt { name: node.name.clone(), team: d.team | 1 << 27, pos, max_range_sq: r * r, sensed: !d.manual && !d.autoscan });
    } else {
        chain.push(node);
        for c in &node.children {
            scan_places(c, defs, chain, out);
        }
        chain.pop();
    }
}

/// Lane sense4: the turrets LoadTurrets makes (in [`load`]'s order) with their places and ranges for the target lists.
/// A landmark is the world's child (its chain starts at it); the world's own children start theirs. `pos` None: the
/// yaw joint or fire point not found (SampleDynamics leaves m_300 the identity: m_posW then 0 -- refused instead).
pub fn turret_ents(landmarks: &[Node], world: &Node, turrets: &[Def]) -> Vec<TurretEnt> {
    let mut out = vec![];
    for l in landmarks {
        scan_places(l, turrets, &mut vec![], &mut out);
    }
    if !(turrets.is_empty() || world.kind == Kind::Cell || world.name.is_empty()) && prefix_match(turrets, &world.name).is_none() {
        for c in &world.children {
            scan_places(c, turrets, &mut vec![], &mut out);
        }
    }
    out
}
