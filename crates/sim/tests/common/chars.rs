//! Lane S31: the SEALs' bodies in the grid, shared by `hitbox_record`, `stun_record` and `proj_record`
//! (lane S30's hitbox_record machinery moved here): every SEAL the record poses made
//! (`gamez::chars::Cast::make`), posed (the player's from his record's pose lines, the others by
//! `sim::aipose::run` free) and put in the grid after each cell's own node, the last moved first; and a
//! `[di]` line's character hits computed under the decomp's own-body rule.
//!
//! The own-body rule (the decomp's): a set ignores its `m_Node` (`[di]`'s ignored node: the batch's
//! `node == d->m_Node` marks the set done for the node's whole tree, NodeGetIntersect returns); and
//! every CWorld::GetIntersect / GetIntersects a SEAL asks of its own (seal.cpp's ledge, ground, wall
//! and corner probes, seal_env.cpp's and seal_body.cpp's, seal_control.cpp's peek room, seal_ai.cpp's
//! launcher line -- every such site under zseal/) is bracketed by `GetNode()->SetActive(false)` and the
//! old setting put back: GetNextAtom skips an inactive node and NodeGetIntersect returns at it. So an
//! `I` line asked inside a SEAL's phase (`s <id>`) meets every body but the asker's; a batch (`B`, `A`)
//! line meets every body but its ignored node's. (The camera's chord and tether -- camera.cpp's
//! ClipChord and the tether's batch -- switch the followed SEAL off the same way: those lines are asked
//! outside every SEAL's phase, `s -1`; lane S33: the record names them -- see `LogFrame::di_cam`.)
#![allow(dead_code)]
use sim::aipose::{self, Mode};
use sim::collide::{self, DiLine, Hit};
use sim::record;
use std::collections::{BTreeMap, HashMap};

pub type P = [f32; 3];
pub type Q = [f32; 4];

pub fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// A frame of the record as the bodies need it.
pub struct LogFrame {
    pub n: usize,
    pub di: Vec<DiLine>,
    /// each [di] line's asking SEAL (`s <id>`, -1 outside every SEAL's phase)
    pub di_s: Vec<i64>,
    /// (lane S33) each [di] line asked inside the camera's ClipChord or ClipCameraChord (socom-port's `c <followed>
    /// <carried>` group after `s`): the followed SEAL's node name and the carried SEAL's, both switched off
    /// there (camera.cpp: `GetNode(m_entity)->SetActive(false)`, and m_bc's carried SEAL's) -- None outside
    pub di_cam: Vec<Option<(Option<Vec<u8>>, Option<Vec<u8>>)>>,
    /// (lane S33) each [di] line asked inside the player's CZSealBody::CheckDIShoot (between the port's `[sim] Ac`
    /// and `[sim] AC` lines, the hook's bracket): the camera's shot check -- IntersectsPast and func_005B6240
    /// switch the SEAL's own node off round their GetIntersects (seal_env.cpp), though asked outside its phase
    pub di_shoot: Vec<bool>,
    shoot: bool,
    /// each [di] line came after the player's `e` line (the frame's entity ticks done)
    pub di_late: Vec<bool>,
    late: bool,
    /// the SEALs at the frame's end: id -> (place, quaternion)
    pub seals: HashMap<u32, (P, Q)>,
    /// Xg: (id, the blast's point)
    pub xg: Vec<(u32, P)>,
    /// (the asking SEAL's id, the node its set ignores)
    pub own: Vec<(u32, Vec<u8>)>,
}

/// The record's frames: every `[di] ` line kept in order (a line `parse_di` refuses is a panic, as the
/// record tests' own parsers have it -- the lines index alike).
pub fn frames(log: &str) -> Vec<LogFrame> {
    let mut v: Vec<LogFrame> = vec![];
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[sim] F ") {
            let n = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
            v.push(LogFrame { n, di: vec![], di_s: vec![], di_cam: vec![], di_shoot: vec![], shoot: false, di_late: vec![], late: false, seals: HashMap::new(), xg: vec![], own: vec![] });
        } else if let Some(f) = v.last_mut() {
            if line.starts_with("[di] ") {
                let d = collide::parse_di(line, false).unwrap_or_else(|| panic!("bad line {line}"));
                // `... cam <0|1> s <id>` and (lane S33) inside the camera's probes ` c <followed> <carried>`
                let t: Vec<&str> = line.split(' ').collect();
                let ci = t.iter().rposition(|x| *x == "cam");
                let at = |k: usize| ci.and_then(|c| t.get(c + k)).copied();
                let s = if at(2) == Some("s") { at(3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(-1) } else { -1 };
                let name = |x: Option<&str>| x.filter(|x| *x != "-").map(|x| x.as_bytes().to_vec());
                f.di_cam.push((at(4) == Some("c")).then(|| (name(at(5)), name(at(6)))));
                f.di_shoot.push(f.shoot);
                if let Some(n) = &d.set.ignore
                    && s >= 0
                {
                    f.own.push((s as u32, n.clone()));
                }
                f.di.push(d);
                f.di_late.push(f.late);
                f.di_s.push(s);
            } else if line.starts_with("[sim] Ac ") {
                f.shoot = true;
            } else if line.starts_with("[sim] AC ") {
                f.shoot = false;
            } else if line.starts_with("[sim] e ") {
                f.late = true;
            } else if let Some(r) = line.strip_prefix("[sim] S ") {
                let t: Vec<&str> = r.split(' ').collect();
                let h = |k: usize| record::hexf(t[k]).unwrap();
                if let (Ok(id), Some(p)) = (t[0].parse::<u32>(), t.iter().position(|x| *x == "pos")) {
                    let q = t.iter().position(|x| *x == "quat").unwrap();
                    f.seals.insert(id, ([h(p + 1), h(p + 2), h(p + 3)], [h(q + 1), h(q + 2), h(q + 3), h(q + 4)]));
                }
            } else if let Some(r) = line.strip_prefix("[sim] Xg ") {
                let t: Vec<&str> = r.split(' ').collect();
                let k = t.iter().position(|x| *x == "from").unwrap();
                if t[k + 1] != "-" {
                    let h = |k: usize| record::hexf(t[k]).unwrap();
                    f.xg.push((t[0].parse().unwrap(), [h(k + 1), h(k + 2), h(k + 3)]));
                }
            }
        }
    }
    v
}

/// The SEALs' node names: the head ray's ignored node at an Xg line is the SEAL's own; then a SEAL's
/// own probes (a batch in its phase ignoring a node) for a stretch before any blast.
pub fn names(frs: &[LogFrame]) -> HashMap<u32, Vec<u8>> {
    let mut names: HashMap<u32, Vec<u8>> = HashMap::new();
    for f in frs {
        for (id, from) in &f.xg {
            for d in &f.di {
                if d.kind == b'B' && d.set.buf == 64 && bits(d.set.tail) == bits(*from)
                    && let Some(n) = &d.set.ignore
                {
                    names.entry(*id).or_insert_with(|| n.clone());
                }
            }
        }
    }
    for f in frs {
        for (id, n) in &f.own {
            names.entry(*id).or_insert_with(|| n.clone());
        }
    }
    names
}

/// The weapon a SEAL's record shows it holding: the first pose line's kit item (`wi`), none for -1.
fn held_of(rec: &record::Record) -> Option<u8> {
    rec.frames
        .iter()
        .flat_map(|f| f.pose.iter())
        .find_map(|(_, l)| l.ax.as_ref().and_then(|a| a.vel).map(|v| v.2))
        .and_then(|w| u8::try_from(w).ok())
}

/// The player SEAL's id (ftsGetPlayer's, every mission record's).
pub const PLAYER: u32 = 2;

/// The variants the negative controls ask of the bodies.
#[derive(Clone, Copy, Default)]
pub struct Opts {
    /// each SEAL's first pose throughout
    pub unposed: bool,
    /// the satchel worn on the back left hidden (EnableMPBombGear(false) at creation)
    pub satchel_hidden: bool,
    /// the bones' box DIs dropped
    pub no_box: bool,
    /// (lane S33) the satchel by `sim::kit::mp_bomb_gear`'s negative control (0: the model)
    pub satchel_ctl: u8,
}

pub struct Bodies {
    pub names: HashMap<u32, Vec<u8>>,
    pub seals: HashMap<u32, gamez::chars::Seal>,
    /// each SEAL's parts at each frame's end (the d stage)
    pub ends: HashMap<u32, BTreeMap<usize, sim::pose::Parts>>,
    pub first_pose: HashMap<u32, sim::pose::Parts>,
    pub person: usize,
    /// the SEALs in the cells' lists: the last moved first (the later entity)
    pub order: Vec<u32>,
    /// (id, stages agreeing, stages, refused) of each posed AI SEAL
    pub posed: Vec<(u32, [usize; 4], [usize; 4], usize)>,
    /// (lane S35) (id, frames carried, carried parts equal to the record's d line, the control's equal, the control's
    /// first frame differing) of each posed AI SEAL: the frames its pose does not tick
    pub carried: Vec<(u32, usize, usize, usize, Option<usize>)>,
    /// (lane S31) whether each SEAL wears its satchel: EnableMPBombGear(false) hides it at creation and
    /// CZSealBody::OnMissionStart's CZKit::PostSetupItems shows it again when the kit holds item 152 (the
    /// satchel charge) or 154 (the MP bomb) with rounds in a magazine (seal_kit.cpp, OVL2 0x5C7840) --
    /// the port's own run confirms it (EnableMPBombGear(true) from PostSetupItems for SEALs 2-5). The
    /// player's from his record's kit line (`[sim] Wa`: the items, magazines and reloads); another's
    /// from its type's weapons (the custom type's loadout: a weapon whose ID is 152 or 154 with rounds and
    /// magazines -- none written, its ZWEAPON entry's, SetupCharacterWeapon's copy); `None` where neither
    /// says (fed: shown). The AI's kits are not traced: the port's own run (a debugging hook on
    /// EnableMPBombGear, lane S31) called it with true from PostSetupItems for the player and teammates.
    pub satchel: HashMap<u32, Option<bool>>,
    /// (lane S33) every SEAL's kit as PostSetupItems left it (socom-port's `[sim] Wk`: the SEAL's id -> the
    /// Satchel node's m_active after the call, the kit); empty in a record made before the line
    pub kits: BTreeMap<u32, (i32, sim::record::KitLine)>,
    /// (lane S33) the negative control of the camera's switch-off: the followed and carried SEALs left on in
    /// the camera's probes
    pub camera_on: std::cell::Cell<bool>,
    /// (lane S33) the negative control of CheckDIShoot's switch-off: the player's own body met by his shot check
    pub shoot_on: std::cell::Cell<bool>,
}

pub struct Disc<'a> {
    pub files: &'a mut gamez::files::Files,
    pub ovl: &'a overlay::Overlays,
    pub vu0: &'a mut sim::body::Vu0,
}

impl Bodies {
    /// Every SEAL the record poses (the player and each `[ai] <id> PN`), made and posed; an error when
    /// the record poses no other SEAL (a `PLAT_POSE_TRACE=1` record: its bodies cannot be built).
    pub fn load(dx: Disc, assets: &mut gamez::world::Assets, world: &gamez::world::World, mats: &sim::material::Materials, log: &str, frs: &[LogFrame]) -> Result<Bodies, String> {
        let Disc { files, ovl, vu0 } = dx;
        let mut ai_ids: Vec<u32> = vec![];
        for l in log.lines() {
            if let Some(r) = l.strip_prefix("[ai] ")
                && let Some((id, rest)) = r.split_once(' ')
                && rest.starts_with("PN ")
                && let Ok(id) = id.parse::<u32>()
                && !ai_ids.contains(&id)
            {
                ai_ids.push(id);
            }
        }
        if ai_ids.is_empty() {
            return Err("the record poses no other SEAL (PLAT_POSE_TRACE=2 wanted)".into());
        }
        let names = names(frs);
        let tables = sim::pose::LookTables::from_overlay(&ovl.zsealetc, vu0).ok_or("the look tables")?;
        let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).ok_or("names")?;
        let player = record::parse(log);
        let mut ends: HashMap<u32, BTreeMap<usize, sim::pose::Parts>> = HashMap::new();
        let pid = PLAYER;
        {
            let m = ends.entry(pid).or_default();
            for f in &player.frames {
                if let Some(d) = f.pose('d') {
                    m.insert(f.n, sim::pose::Parts::from_record(&player.parts, d).ok_or("the player's parts")?);
                }
            }
        }
        let mut types: HashMap<u32, String> = HashMap::new();
        let mut held_ids: HashMap<u32, u8> = HashMap::new();
        types.insert(pid, player.char_type.as_ref().ok_or("the player's type")?.0.clone());
        if let Some(w) = held_of(&player) {
            held_ids.insert(pid, w);
        }
        let mut posed = vec![];
        let mut carried = vec![];
        for &id in &ai_ids {
            let rec = record::seal_pose_record(log, id);
            if rec.parts.is_empty() {
                continue;
            }
            if let Some((t, _)) = &rec.char_type {
                types.insert(id, t.clone());
            }
            if let Some(w) = held_of(&rec) {
                held_ids.insert(id, w);
            }
            let motion = super::motion_for(files, &rec);
            let sets = gamez::animset::AnimSets::load(files, &builtin, &motion).ok_or("animset.rdr")?;
            let r = aipose::run(&rec, &aipose::Inputs { motion: &motion, tables: &tables, prone: aipose::prone_script(&sets, &motion) }, vu0, Mode::Free);
            posed.push((id, r.same, r.n, r.refused.values().sum()));
            // (lane S35) a frame whose pose does not tick (no q line: an AI not yet awake, or dead) leaves the parts as
            // they were -- the d line's parts frozen (an asleep walker's from the mission's start, a corpse's from its
            // last tick: s35-meet's walkers 6 and 7). Carried forward from this side's last d stage (before the
            // first tick, the record's first pose -- aipose's free start), each held to the record's d line
            let mut d = r.parts_d;
            let mut last: Option<sim::pose::Parts> = None;
            let mut first: Option<sim::pose::Parts> = None;
            let (mut n, mut same, mut ctl_same, mut ctl_first) = (0, 0, 0, None);
            for f in &rec.frames {
                if let Some(p) = d.get(&f.n) {
                    last = Some(p.clone());
                    continue;
                }
                let Some(pd) = f.pose('d') else { continue };
                let rp = sim::pose::Parts::from_record(&rec.parts, pd).ok_or("a SEAL's first parts")?;
                let first = first.get_or_insert_with(|| rp.clone()).clone();
                let p = last.clone().unwrap_or_else(|| first.clone());
                n += 1;
                same += p.diff(pd).is_none() as usize;
                // (the negative control: the frozen pose the record's first throughout -- a corpse in its starting stance)
                if first.diff(pd).is_none() {
                    ctl_same += 1;
                } else {
                    ctl_first.get_or_insert(f.n);
                }
                last = Some(p.clone());
                d.insert(f.n, p);
            }
            carried.push((id, n, same, ctl_same, ctl_first));
            ends.insert(id, d);
        }
        // the SEALs made: each UiCharType<i+1> a copy of its vehicles.rdr entry's character (DEPLOY's custom
        // types: the mission's UiVehicles), its weapons the base type's
        let rdr = gamez::chars::read_rdr(files, b"character.rdr").ok_or("character.rdr")?;
        let mut cast = gamez::chars::Cast::open(&rdr);
        let zw = files
            .disc_file("run/zweapon.zar")
            .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
            .and_then(|z| z.root.find(b"zweapon.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
            .map(|r| ui::equip::Weapons::read(&r))
            .ok_or("zweapon.rdr")?;
        cast.weapons = zw.list.iter().map(|x| (x.name.clone(), x.id, x.model.clone())).collect();
        let z = files.open("run/sp/m51/readerm.zar").and_then(|f| gamez::zar::Zar::open(&f, 0, 1)).ok_or("readerm.zar")?;
        let read = |n: &[u8]| z.root.find(n).and_then(|k| z.fetch(k)).and_then(gamez::rdr::create);
        let (mission, vehicles) = (read(b"mission.rdr").ok_or("mission.rdr")?, read(b"vehicles.rdr").ok_or("vehicles.rdr")?);
        let mut by_entry: Vec<(Vec<u8>, Vec<u8>)> = vec![];
        for e in vehicles.item(0).ok_or("vehicles")?.items() {
            let Some(name) = gamez::rdr::find_string(e, b"name").flatten() else { continue };
            let ch = gamez::rdr::find_string(e, b"character").flatten().unwrap_or(b"");
            by_entry.push((name.to_vec(), ch.to_vec()));
        }
        let ui = gamez::rdr::findtag(&mission, b"UiVehicles").and_then(|f| f.value()).ok_or("UiVehicles")?;
        for i in 0..ui.count().min(32) {
            let Some(want) = ui.item(i).and_then(|it| gamez::rdr::find_string(it, b"Name").flatten()) else { continue };
            let Some(e) = by_entry.iter().find(|(n, _)| n.eq_ignore_ascii_case(want)) else { continue };
            let base = cast.chars.find(&e.1).ok_or("the base type")?;
            let mut weapons = cast.chars.types[base].weapons.clone();
            // (the custom type's weapons are DEPLOY's loadout: the held one first, as the record names it)
            let tname = format!("UiCharType{}", i + 1);
            if let Some((sid, _)) = types.iter().find(|(_, t)| **t == tname)
                && let Some(w) = held_ids.get(sid).and_then(|&w| zw.get(w))
            {
                weapons.insert(0, (w.name.clone(), None, 0, 0));
            }
            cast.chars.create_custom(tname.as_bytes(), &e.1, weapons);
        }
        let pname: Vec<u8> = ovl.ftscore.at(0x3FD328, 32).ok_or("OVL1")?.iter().take_while(|&&b| b != 0).copied().collect();
        let person = mats.resolve(&pname);
        let mut order: Vec<u32> = ends.keys().copied().collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        let mut seals = HashMap::new();
        for &id in &order {
            let ty = cast.chars.find(types.get(&id).ok_or("a SEAL's type")?.as_bytes()).ok_or("the SEAL's type")?;
            let name = names.get(&id).cloned().unwrap_or_default();
            let ctl = if id == pid { gamez::chars::Control::Player } else { gamez::chars::Control::Ai };
            let s = cast.make(assets, world, ty, &name, ctl, &gamez::chars::IDENTITY).ok_or(format!("SEAL {id} not made"))?;
            seals.insert(id, s);
        }
        // the satchel by the kit (see `satchel`): (lane S33) each SEAL's own kit where the record has its Wk line
        let kits = record::kit_starts(log);
        let mut satchel = HashMap::new();
        let bomb = |id: u8| id == 152 || id == 154;
        for &id in &order {
            let v = if !kits.is_empty() {
                kits.get(&id).map(|(_, k)| sim::kit::mp_bomb_gear(k, 0))
            } else if id == pid {
                log.lines().find_map(|l| l.strip_prefix("[sim] Wa ")).map(|r| {
                    let t: Vec<&str> = r.split(' ').collect();
                    let mut has = false;
                    let mut k = 0;
                    while k < t.len() {
                        if t[k] == "i" && k + 13 < t.len() {
                            let item = t[k + 1].parse::<i32>().unwrap_or(-1);
                            let rounds = t[k + 3..k + 14].iter().any(|x| x.parse::<i32>().unwrap_or(0) > 0);
                            has |= item >= 0 && bomb(item as u8) && rounds;
                            k += 14;
                        } else {
                            k += 1;
                        }
                    }
                    has
                })
            } else {
                let ty = cast.chars.find(types.get(&id).ok_or("a SEAL's type")?.as_bytes()).ok_or("the SEAL's type")?;
                let ws = &cast.chars.types[ty].weapons;
                if std::env::var("CHARS_DEBUG").is_ok() {
                    println!("SEAL {id} type {} weapons {:?}", types[&id], ws.iter().map(|w| (String::from_utf8_lossy(&w.0).into_owned(), w.1.as_ref().map(|x| String::from_utf8_lossy(x).into_owned()), w.2, w.3)).collect::<Vec<_>>());
                }
                if ws.is_empty() {
                    None
                } else {
                    // (a weapon with no counts written takes its ZWEAPON entry's Ammo_Capacity and NumMags:
                    // SetupCharacterWeapon's copy, `ui::equip::Weapons::setup`)
                    Some(ws.iter().any(|(name, _, count, mags)| {
                        zw.list.iter().any(|w| {
                            w.name == *name && bomb(w.id) && if *count > 0 || *mags > 0 { *count > 0 && *mags > 0 } else { w.ammo_capacity > 0 && w.num_mags > 0 }
                        })
                    }))
                }
            };
            satchel.insert(id, v);
        }
        let first_pose = order.iter().filter_map(|id| Some((*id, ends.get(id)?.values().next()?.clone()))).collect();
        Ok(Bodies { names, seals, ends, first_pose, person, order, posed, carried, satchel, kits, camera_on: std::cell::Cell::new(false), shoot_on: std::cell::Cell::new(false) })
    }

    /// The characters as a frame's end left them (its parts after the d stage, its S lines), or none
    /// when a SEAL has no pose or place there.
    pub fn nodes(&self, at: &LogFrame, o: Opts) -> Result<Option<Vec<gamez::node::Node>>, String> {
        let mut nodes = vec![];
        for &id in &self.order {
            let parts = if o.unposed { self.first_pose.get(&id) } else { self.ends.get(&id).and_then(|m| m.get(&at.n)) };
            let (Some(parts), Some(&(pos, quat))) = (parts, at.seals.get(&id)) else {
                return Ok(None);
            };
            let kit = (o.satchel_ctl > 0).then(|| self.kits.get(&id)).flatten();
            let worn = !o.satchel_hidden
                && kit.map_or_else(|| self.satchel.get(&id).copied().flatten().unwrap_or(true), |(_, k)| sim::kit::mp_bomb_gear(k, o.satchel_ctl));
            let shown: &[&[u8]] = if worn { &[b"Satchel"] } else { &[] };
            let mut n = aipose::char_node(&self.seals[&id], parts, quat, pos, self.person, Some(b"rifle"), shown).map_err(|e| format!("SEAL {id}: {e}"))?;
            if o.no_box {
                n.walk_mut(&mut |x| x.dis.retain(|d| !d.points.is_empty()));
            }
            nodes.push(n);
        }
        Ok(Some(nodes))
    }

    /// A `[di]` line's set walked against the world and the characters now in `col` (`set_chars`): its
    /// hits. `asker` the line's `s`: an `I` line asked in a SEAL's phase leaves that SEAL's node switched
    /// off (the decomp's SetActive(false) bracket); `own_rule` false is the negative control (every body
    /// met but the set's ignored node).
    pub fn walk(&self, col: &mut collide::Collide, vu0: &mut sim::body::Vu0, d: &DiLine, asker: i64, own_rule: bool) -> Vec<Hit> {
        self.walk_cam(col, vu0, d, asker, None, own_rule)
    }

    /// [`walk`](Self::walk) of a frame's `k`th `[di]` line, with (lane S33) the camera's switch-off: a line
    /// asked inside CAppCamera::ClipChord or ClipCameraChord (its `c` group) meets no body of the followed
    /// SEAL nor of the one it carries -- both switched off round the camera's GetIntersects and its feelers'
    /// GetIntersectBatch alike (camera.cpp) -- unless `camera_on` (the negative control).
    /// (lane S33) and the player's shot check: a line inside CheckDIShoot (`di_shoot`) is the player's own
    /// (the asker his, as a line in his phase) unless `shoot_on` (the negative control).
    pub fn walk_line(&self, col: &mut collide::Collide, vu0: &mut sim::body::Vu0, f: &LogFrame, k: usize, own_rule: bool) -> Vec<Hit> {
        self.walk_cam(col, vu0, &f.di[k], self.asker(f, k), f.di_cam.get(k).and_then(|c| c.as_ref()), own_rule)
    }

    /// A frame's `k`th line's asking SEAL: its `s`, or (lane S33) the player inside his CheckDIShoot.
    pub fn asker(&self, f: &LogFrame, k: usize) -> i64 {
        if f.di_s[k] < 0 && f.di_shoot.get(k) == Some(&true) && !self.shoot_on.get() { PLAYER as i64 } else { f.di_s[k] }
    }

    pub fn walk_cam(&self, col: &mut collide::Collide, vu0: &mut sim::body::Vu0, d: &DiLine, asker: i64, cam: Option<&(Option<Vec<u8>>, Option<Vec<u8>>)>, own_rule: bool) -> Vec<Hit> {
        let mut off: Vec<Vec<u8>> = vec![];
        if own_rule && d.kind == b'I' && asker >= 0
            && let Some(n) = self.names.get(&(asker as u32))
        {
            off.push(n.clone());
        }
        if let Some((a, b)) = cam
            && !self.camera_on.get()
        {
            off.extend(a.iter().chain(b.iter()).cloned());
        }
        let saved = (!off.is_empty()).then(|| {
            let all = col.chars.clone();
            col.chars.retain(|c| !off.contains(&c.node.name));
            all
        });
        let ig = d
            .set
            .ignore
            .as_ref()
            .and_then(|n| col.chars.iter().find(|c| &c.node.name == n))
            .map_or(std::ptr::null(), |c| &c.node as *const gamez::node::Node);
        let mut sets = [d.set.clone()];
        col.camera_flag = d.cam == Some(true);
        match d.kind {
            b'B' => col.batch(vu0, &mut sets, &[ig]),
            b'I' => col.intersect(vu0, &mut sets[0], ig),
            _ => col.altitude(vu0, &mut sets[0], ig),
        }
        if let Some(all) = saved {
            col.chars = all;
        }
        std::mem::take(&mut sets[0].hits)
    }

    /// The SEAL whose body holds a hit (its node within the SEAL's tree in `col`), or none (the world's).
    pub fn owner(&self, col: &collide::Collide, h: &Hit) -> Option<u32> {
        for c in &col.chars {
            let mut found = false;
            fn walk(n: &gamez::node::Node, p: *const gamez::node::Node, found: &mut bool) {
                if std::ptr::eq(n, p) {
                    *found = true;
                }
                for k in &n.children {
                    if !*found {
                        walk(k, p, found);
                    }
                }
            }
            walk(&c.node, h.node_ptr, &mut found);
            if found {
                return self.names.iter().find(|(_, v)| **v == c.node.name).map(|(k, _)| *k);
            }
        }
        None
    }
}

/// A hit's key for comparing against the record: point, normal, flags and node name.
pub fn key(h: &Hit) -> ([u32; 3], [u32; 3], u32, Vec<u8>) {
    (bits(h.pos), bits(h.norm), h.flags, h.node.clone())
}
