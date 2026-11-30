//! Lane n3 (N3 step 3): the Hit on the victim's console. Each Hit message `net::recv` hands the game for the local
//! SEAL goes through `lan::hit::victim` (the damage, UpdateHealth, the death's killer and weapon), the victim's health
//! starting from its character type's HEALTH_PARAMS (character.rdr through the map's package, the type the SEAL's
//! own SealState names; no vest -- see below). Held to what the victim's console then SENDS of its own SEAL: the six health
//! fields (17-22) of its next `field out` carrying them, and at the killing hit the death's update (24 the killer,
//! 25 the weapon). The game's major state is the GameState object's (its flags word, bits 3-6) as received.

use net::app::Msg;
use net::recv::{Event, Feed};
use net::record::{self, Dir};
use net::rt::Body;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    ents.sort();
    let has_live = ents.iter().any(|p| p.file_name().is_some_and(|n| n == "net.live"));
    for p in ents {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() && name != "mc" {
            files(&p, out);
        } else if name == "net.live" || name == "net.replay" || (name == "run.log" && !has_live) {
            out.push(p);
        }
    }
}

fn software_key() -> Option<net::crypt::KeyPair> {
    let mut disc = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).ok()?;
    net::crypt::KeyPair::software(|va, n| ovl.zsealetc.at(va, n).map(|s| s.to_vec()))
}

/// The map's character types (character.rdr through its package).
fn characters(map: &str) -> Option<gamez::chars::Characters> {
    let disc = oracle::disc()?;
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with(&format!("/{map}.zdb")))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    let rdr = gamez::chars::read_rdr(&mut files, b"character.rdr")?;
    Some(gamez::chars::Characters::open(&rdr, &mut gamez::chars::BodyIds::default()))
}

#[test]
fn hit_on_the_victim() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    if paths.is_empty() {
        println!("SKIP: no records");
        return;
    }
    let Some(key) = software_key() else {
        println!("SKIP: no disc (the software key pair is OVL2's)");
        return;
    };
    let Some(chars) = characters("mp2") else {
        println!("SKIP: no disc (character.rdr)");
        return;
    };
    let (mut hits, mut held, mut deaths, mut deaths_held) = (0, 0, 0, 0);
    let mut fails = Vec::new();
    for path in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let mut feed = Feed::new(key.clone());
        // this console's own SEAL: its object, its state as sent (the six health bytes, field by field)
        let mut mine: Option<(u16, Vec<u8>)> = None;
        let mut health: Option<sim::damage::Health> = None;
        let mut sent = [255u8; 6];
        // hits taken and not yet seen sent: (field, the bytes this side computed, the death)
        let mut pending: Vec<(u32, [u8; 6], Option<(u16, u8)>)> = Vec::new();
        for line in text.lines() {
            if let Some(record::Event::Datagram(l)) = record::event(line)
                && l.dir == Dir::Out
                && mine.is_none()
                && let Ok(d) = feed.session.decode(l.peer(), &l.bytes)
                && let Body::Dme(recs) = &d.body
            {
                for r in recs {
                    if let net::dme::Record::Dme(net::dme::Dme::FullUpdate(u)) = r
                        && u.head.class == 0
                    {
                        let mut data = vec![0u8; 0x90];
                        for f in u.fields() {
                            data[net::recv::field_range(0, f.field).unwrap()].copy_from_slice(&f.data);
                        }
                        mine = Some((u.head.index, data));
                    }
                }
            }
            if let Some(record::Event::FieldOut { field, index, class: 0, pairs, .. }) = record::event(line)
                && mine.as_ref().is_some_and(|m| m.0 == index)
            {
                let mut now = sent;
                let mut changed = false;
                let mut death_seen = (None, None);
                for (id, rg) in net::send::update_fields(0, &pairs).unwrap() {
                    match id {
                        17..=22 => {
                            now[id as usize - 17] = pairs[rg.start];
                            changed = true;
                        }
                        24 => death_seen.0 = Some(u16::from_le_bytes([pairs[rg.start], pairs[rg.start + 1]])),
                        25 => death_seen.1 = Some(pairs[rg.start]),
                        _ => {}
                    }
                }
                if changed && !pending.is_empty() {
                    let (at, want, death) = pending.remove(0);
                    if want == now {
                        held += 1;
                    } else {
                        fails.push(format!("{} hit at {at}: health {want:?}, sent at {field} {now:?}", path.display()));
                    }
                    if let Some((killer, item)) = death {
                        if death_seen == (Some(killer), Some(item)) {
                            deaths_held += 1;
                        } else {
                            fails.push(format!("{} death at {at}: killer {killer} item {item}, sent {death_seen:?}", path.display()));
                        }
                    }
                    pending.clear();
                }
                sent = now;
                continue;
            }
            let Some((field, events)) = feed.line(line) else { continue };
            for e in events {
                let Event::Msg(Msg::Hit(h)) = e else { continue };
                let Some((me, data)) = &mine else { continue };
                if h.victim != *me {
                    continue;
                }
                // the major state the GameState object carries (m_18's bits 3-6)
                let major = feed.rx.objects.values().find(|o| o.class == 4).map(|o| (o.data[0x18] >> 3) & 15).unwrap_or(0);
                if !lan::hit::handled(0, major) {
                    println!("{}: hit at {field} not in play (major {major})", path.display());
                    continue;
                }
                let hp = health.get_or_insert_with(|| {
                    let name: Vec<u8> = data[0x14..0x34].iter().copied().take_while(|&b| b != 0).collect();
                    let i = chars.find(&name).unwrap_or_else(|| panic!("no character type {}", String::from_utf8_lossy(&name)));
                    let p = chars.types[i].health;
                    // the kit's vest (CZKit::PostSetupItems, items 201/202) is not applied: the packed weapons'
                    // halfword packing of item and ammunition is not written here, and the reference victims' kits
                    // hold none (the kill record's [sim] Wk: 57, 5, 121, 126, 194)
                    let h = sim::damage::Health { ffc: p[0], armor: p[1], max: p[2], health: 1.0, alive: true };
                    println!("{}: the victim {me} is {} (health {:?} armour {:?})", path.display(), String::from_utf8_lossy(&name), h.ffc, h.armor);
                    h
                });
                hits += 1;
                let t = lan::hit::victim(hp, &h, h.shooter).expect("the hit");
                if t.death.is_some() {
                    deaths += 1;
                }
                println!(
                    "{}: hit at {field} part {} damage {} pierce {}: health bytes {:?}, alive {}{}",
                    path.display(),
                    h.part,
                    h.damage,
                    h.pierce,
                    lan::hit::health_bytes(hp),
                    hp.alive,
                    if t.death.is_some() { " -- the death" } else { "" }
                );
                if t.update.died.is_some() || hp.alive {
                    pending.push((field, lan::hit::health_bytes(hp), t.death));
                }
            }
        }
    }
    println!("ALL: {hits} hits on a local victim, {held} health updates held, {deaths} deaths ({deaths_held} held)");
    for f in &fails {
        println!("FAIL {f}");
    }
    assert!(fails.is_empty());
}
