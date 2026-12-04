//! Lane ai29: the death's kit drop (func_005A0040, `sim::pickup`) held to the port's record **ai29-die-1**
//! (`~/.cache/socom-combat/ai29-die-1`: cb-die-1's run -- `PLAT_SIM_TRACE=2 PLAT_CB_TRACE=1 PLAT_CB_PLAYER_WEAK=1` on
//! test/sim_combat_die.pad, socom-port branch ai with lane ai29's `[cb] Kd/Ka/Ki/Kp`: func_005A0040's entry, DropAmmo,
//! DropItem, every CPickup::Create). SOCOM_PICKUP_REC overrides.
//!
//! The mission's own pickups (ftsFixupAiMap's, the `Kp` lines before the first death) are fed as the list's start;
//! every func_005A0040 call is then run on `sim::pickup::death_drop` with the record's team, place and kit indices (a kit
//! of the line's primary and pistol, each with rounds: the box the record makes says the stash held some) and the
//! weapons' places fed from the record's `Kp` lines (PartInSpace of the posed parts: written, not held here) -- the
//! gate (`m_team & 2`: the player's 0x84000006 drops nothing, the walkers' 0x40000020 do), IsWeaponNear's answers, the
//! pickups made (kind, owner, item, id, order), the box's place (posW, unturned) and the second call of a death (the
//! twitch's callback: both weapons near, the stash empty -- nothing) held. Control: IsWeaponNear always false (the second
//! calls drop again).

use sim::pickup::{Dying, Made, Pickup, Pickups, death_drop};

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hexf {s}"))
}

#[derive(Debug)]
enum L {
    Kd { id: u32, team: u32, pri: (i32, i32, i32), sec: (i32, i32, i32), pos: [f32; 3], q: [f32; 4] },
    Kp { owner: u32, kind: u8, id: u16, item: i32, pos: [f32; 3], m: [f32; 9] },
    Other,
}

fn parse(line: &str) -> L {
    let t: Vec<&str> = line.split_whitespace().collect();
    let i = |k: usize| t[k].parse::<i64>().unwrap();
    match t.get(1).copied() {
        Some("Kd") => L::Kd {
            id: i(2) as u32,
            team: i(4) as u32,
            pri: (i(8) as i32, i(9) as i32, i(11) as i32),
            sec: (i(13) as i32, i(14) as i32, i(16) as i32),
            pos: [hexf(t[18]), hexf(t[19]), hexf(t[20])],
            q: [hexf(t[22]), hexf(t[23]), hexf(t[24]), hexf(t[25])],
        },
        Some("Kp") => L::Kp {
            owner: i(2) as u32,
            kind: i(3) as u8,
            id: i(4) as u16,
            item: i(6) as i32,
            pos: [hexf(t[8]), hexf(t[9]), hexf(t[10])],
            m: std::array::from_fn(|k| hexf(t[12 + k])),
        },
        _ => L::Other,
    }
}

fn quat_of(m: &[f32; 9]) -> [f32; 4] {
    sim::body::Quat::from_matrix(&[[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]).0
}

/// Runs every death on the record; `never_near` the control. Returns (calls, calls held, pickups made and held).
fn run(lines: &[L], never_near: bool) -> (usize, usize, usize, usize) {
    let mut pk = Pickups::default();
    let (mut calls, mut held, mut made, mut made_ok) = (0, 0, 0, 0);
    let mut k = 0;
    // the mission's own pickups: every Kp before the first Kd
    while k < lines.len() && !matches!(lines[k], L::Kd { .. }) {
        if let L::Kp { owner, kind, id, item, pos, m } = &lines[k] {
            pk.list.push(Pickup { owner: *owner, kind: *kind, id: *id, item: *item, pos: *pos, quat: quat_of(m), secondary: false, stash: vec![] });
            pk.next_id = id + 1;
        }
        k += 1;
    }
    pk.start_made = true;
    println!("the mission's own pickups: {} (next id {})", pk.list.len(), pk.next_id);
    // each body's kit, kept across its calls
    let mut kits: std::collections::BTreeMap<u32, sim::kit::Kit> = Default::default();
    while k < lines.len() {
        let L::Kd { id, team, pri, sec, pos, q } = &lines[k] else {
            k += 1;
            continue;
        };
        k += 1;
        let rec: Vec<&L> = lines[k..].iter().take_while(|l| !matches!(l, L::Kd { .. })).filter(|l| matches!(l, L::Kp { .. })).collect();
        calls += 1;
        let kit = kits.entry(*id).or_insert_with(|| {
            let mut kit = sim::kit::Kit::default();
            for (ix, item, _) in [*pri, *sec] {
                if ix >= 0 {
                    let w = sim::kit::KitWeapon { id: item as u8, id_type: sim::zoom::id_type(item as u8), ..Default::default() };
                    while kit.weapons.len() <= ix as usize {
                        kit.weapons.push(None);
                        kit.items.push((0, true));
                        kit.reloads.push([0; 10]);
                    }
                    kit.weapons[ix as usize] = Some(w);
                    kit.items[ix as usize] = (gamez::chars::fire_class(item as u8) as i32, true);
                    kit.reloads[ix as usize][0] = 30;
                }
            }
            kit
        });
        // IsWeaponNear's answers before the run (the primary's after DropAmmo: a box is no weapon)
        let near = |pk: &Pickups, item: i32| if item < 0 { -1 } else { (!never_near && pk.is_weapon_near(item as u8, *pos, 50.0)) as i32 };
        let near_p = near(&pk, pri.1);
        let mut feed = rec.iter().filter_map(|l| match l {
            L::Kp { kind: 8, pos, m, .. } => Some((*pos, quat_of(m))),
            _ => None,
        });
        let mut place = |_: &'static str| -> Result<Option<([f32; 3], [f32; 4])>, &'static str> { Ok(feed.next()) };
        // (the control: an empty list for the near tests -- never near -- the pickups made added to ours after)
        let mut pk2 = if never_near { Pickups { list: vec![], ..pk.clone() } } else { pk.clone() };
        let s = Dying { id: *id, team: *team, remote: false, online: false, spectator: false, ghost: false, respawns: false, pos: *pos, quat: *q, place: &mut place };
        let out = death_drop(&mut pk2, kit, s).expect("death_drop");
        if never_near {
            pk.list.extend(pk2.list);
            pk.next_id = pk2.next_id;
        } else {
            pk = pk2;
        }
        let ours: Vec<&Pickup> = out
            .iter()
            .filter_map(|m| match m {
                Made::Ammo { pickup } | Made::Weapon { pickup, .. } => Some(pickup),
                Made::WaitOn => None,
            })
            .collect();
        let mut ok = ours.len() == rec.len() && (pri.2 == near_p || pri.1 < 0);
        for (o, r) in ours.iter().zip(&rec) {
            let L::Kp { owner, kind, id, item, pos, .. } = r else { unreachable!() };
            let same = o.owner == *owner && o.kind == *kind && o.id == *id && o.item == *item && (o.kind != sim::pickup::PU_AMMO || (o.pos == *pos && o.quat == [0.0, 0.0, 0.0, 1.0]));
            made += 1;
            made_ok += same as usize;
            ok &= same;
            if !same {
                println!("  SEAL {id}: ours {o:?} the record's {r:?}");
            }
        }
        if !never_near {
            println!("  func_005A0040 SEAL {id} team {team:#x} near {near_p}/{}: ours {} pickups, the record's {} -- {}", pri.2, ours.len(), rec.len(), if ok { "held" } else { "DIFFERS" });
        }
        held += ok as usize;
    }
    (calls, held, made, made_ok)
}

#[test]
fn pickup_record() {
    let dir = std::env::var("SOCOM_PICKUP_REC").unwrap_or_else(|_| format!("{}/.cache/socom-combat/ai29-die-1", std::env::var("HOME").unwrap()));
    let path = format!("{dir}/run.log");
    if !gamez::runlog::exists(&path) {
        eprintln!("no record at {dir}: skipped");
        return;
    }
    use std::io::BufRead;
    let lines: Vec<L> = gamez::runlog::open(&path)
        .unwrap()
        .split(b'\n')
        .map(|l| l.unwrap())
        .filter(|l| l.starts_with(b"[cb] K"))
        .map(|l| parse(&String::from_utf8_lossy(&l)))
        .collect();
    let (calls, held, made, made_ok) = run(&lines, false);
    println!("func_005A0040: {held} of {calls} calls held; pickups {made_ok} of {made}");
    assert!(calls > 0 && made > 0);
    assert_eq!(held, calls);
    assert_eq!(made_ok, made);
    let (c, h, _, _) = run(&lines, true);
    println!("control (IsWeaponNear always false): {h} of {c} calls held");
    assert!(h < c, "the control should differ");
}
