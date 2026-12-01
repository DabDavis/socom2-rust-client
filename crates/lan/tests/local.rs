//! Lane n6 (N3's second half, step 4): the LOCAL SEAL's outgoing object updates computed -- `lan::local`'s
//! UpdateLocalSeal fields from the SEAL's state, DME's choice of the fields each `zNetUpdate` sends (due by the LAN
//! schedule's rate in net time, changed: the position by func_002BD270) -- against the instance's own `field out`
//! lines for its SealState object.
//!
//! (lane n20) A log with the kit's fire trace (`[sim] Wf`: netjoin's, netkill2's) takes each gun round from it -- the
//! shot counted and its velocity y kept for the vertical aim (`SaveFireMessage`); the others count the shots from the kit: a round leaving a gun's magazines (fire class 1, 2, 4 -- a
//! grenade is thrown, not `SaveFireMessage`'s) is a shot; major state 5 re-creates the SEAL (the counter 0).
//!
//! The SEAL's state is TAKEN from the instance's `[sim]` lines for its player (the local SEAL's sim is not held whole
//! on the LAN records yet): the `a` line (after PreTick: m_posW, the node's quaternion, the throttles, the desired state
//! and stance) and the `Wa` line (the weapon state, the aim goal), the last before the update. Each field's history is
//! the record's (its first send taken; after each update the record's sends are what DME holds): every update is judged
//! on its own -- which computed fields go out, with which bytes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    ents.sort();
    for p in ents {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() && name != "mc" {
            files(&p, out);
        } else if name == "run.log" {
            out.push(p);
        }
    }
}

#[derive(Default)]
struct Count {
    equal: usize,
    differ: usize,
    missed: usize,
    extra: usize,
    taken: usize,
    first: Option<String>,
}

#[test]
fn local_updates_held() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = std::env::var("NET_RECORDS").unwrap_or(format!("{home}/.cache/socom-netjoin:{home}/.cache/socom-netkill2:{home}/.cache/socom-n6"));
    let mut paths = Vec::new();
    for d in dirs.split(':') {
        files(Path::new(d), &mut paths);
    }
    paths.retain(|p| std::fs::read(p).map(|b| b.windows(10).any(|w| w == b"[sim] a po")).unwrap_or(false));
    if paths.is_empty() {
        println!("SKIP: no SIM=2 LAN records");
        return;
    }
    let mut all: BTreeMap<u8, Count> = BTreeMap::new();
    let mut updates_total = 0usize;
    for path in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        // (lane n21) the object from the record's own trace: lan::local::TraceFeed (lane n20's shots from `[sim] Wf` where
        // the record has it, else from the magazines)
        let mut feed = lan::local::TraceFeed::new(text.contains("\n[sim] Wf "));
        let mut fields = lan::local::Fields::default();
        let mut own: Option<u16> = None;
        let mut pending: Vec<(u8, Vec<u8>)> = vec![];
        let mut counts: BTreeMap<u8, Count> = BTreeMap::new();
        let mut updates = 0usize;
        let mut field = 0u32;
        for line in text.lines() {
            let w: Vec<&str> = line.split(' ').collect();
            feed.line(line);
            if line.starts_with("[sim] ") && !line.starts_with("[sim] F ") {
                continue;
            }
            if line.starts_with("[sim] F ") {
                field = w.get(3).and_then(|x| x.parse().ok()).unwrap_or(field);
                continue;
            }
            if !line.starts_with("[net] ") {
                continue;
            }
            match net::record::event(line) {
                Some(net::record::Event::FieldOut { index, class: 0, pairs, .. }) => {
                    if own.is_none_or(|o| o == index) {
                        own = Some(index);
                        for (id, r) in net::send::update_fields(0, &pairs).unwrap_or_default() {
                            pending.push((id, pairs[r].to_vec()));
                        }
                    }
                }
                Some(net::record::Event::TimeNet { time, .. }) if feed.ready() && own.is_some() => {
                    updates += 1;
                    let before = fields.clone();
                    let obj = feed.obj.clone();
                    let ours = fields.select(time, &obj, &lan::local::COMPUTED);
                    let rec: Vec<&(u8, Vec<u8>)> = pending.iter().filter(|(id, _)| lan::local::COMPUTED.iter().any(|f| f.id == *id)).collect();
                    for (id, b) in &rec {
                        let c = counts.entry(*id).or_default();
                        if !before.sent.contains_key(id) {
                            c.taken += 1;
                            continue;
                        }
                        match ours.iter().find(|(i, _)| i == id) {
                            Some((_, ob)) if ob == b => c.equal += 1,
                            Some((_, ob)) => {
                                c.differ += 1;
                                c.first.get_or_insert(format!("{field} (net {time}): ours {} record {}", hex(ob), hex(b)));
                            }
                            None => {
                                c.missed += 1;
                                c.first.get_or_insert(format!("{field} (net {time}): not sent, record {} (ours {}; last {:?}; obj 7a {} 7c {})", hex(b), hex(&obj_of(&obj, *id)), before.sent.get(id).map(|(t, b)| (*t, hex(b))), obj[0x7a], obj[0x7c]));
                            }
                        }
                    }
                    for (id, ob) in &ours {
                        if before.sent.contains_key(id) && !rec.iter().any(|(i, _)| i == id) {
                            let c = counts.entry(*id).or_default();
                            c.extra += 1;
                            c.first.get_or_insert(format!("{field} (net {time}): sent {}, the record sent none (last {})", hex(ob), hex(&before.sent[id].1)));
                        }
                    }
                    // DME's history is the record's
                    fields = before;
                    for (id, b) in &rec {
                        fields.note(*id, time, b);
                    }
                    pending.clear();
                }
                Some(net::record::Event::TimeNet { .. }) => pending.clear(),
                _ => {}
            }
        }
        println!("{} (object {:?}, {updates} updates):", path.display(), own);
        for (id, c) in &counts {
            println!("    field {id:2}: equal {} differ {} missed {} extra {} (first taken {}){}", c.equal, c.differ, c.missed, c.extra, c.taken, c.first.as_ref().map_or(String::new(), |f| format!("; first {f}")));
            let a = all.entry(*id).or_default();
            a.equal += c.equal;
            a.differ += c.differ;
            a.missed += c.missed;
            a.extra += c.extra;
            a.taken += c.taken;
        }
        updates_total += updates;
    }
    println!("ALL ({} logs, {updates_total} updates):", paths.len());
    for (id, c) in &all {
        println!("    field {id:2}: equal {} differ {} missed {} extra {} (first taken {})", c.equal, c.differ, c.missed, c.extra, c.taken);
    }
    // lane n6 over the default set (21 logs): every computed field's bytes equal wherever both sides send it. Missed:
    // the position and the heading only at the kill record's round end (UpdateLocalSeal from the respawn's path, no
    // tick: 1 update a log); the vertical aim 110 of 1,151 (the aim goal at the end of CSealCtrl::Tick is neither the
    // Wa line's nor the Wd line's: the trace does not hold it)
    for (id, c) in &all {
        assert_eq!(c.differ, 0, "field {id}: a computed field's bytes differ from the record's");
        // (lane n20) the shots counter: the kill record's respawn update sends ReCreate's 0 from a path the trace does not
        // tick (missed), and the object this side last wrote still holds the old count for one update (extra)
        // -- the same for the killer and the death's kind (fields 24, 25), whose only other sends are their first (taken):
        // their values are not held by any comparison on these records yet
        if matches!(*id, 24 | 25 | 32) {
            assert!(c.extra <= c.missed && c.missed <= 3, "field {id}: missed {} extra {} (lane n20: 3 / 3, the respawn)", c.missed, c.extra);
        } else {
            assert_eq!(c.extra, 0, "field {id}: sent where the record sent none");
            assert!(c.missed <= 6, "field {id}: {} record sends not made (lane n6: 6 at most, the round ends)", c.missed);
        }
    }
    if let Some(c) = all.get(&0) {
        assert!(c.equal >= 1065, "field 0: {} equal (lane n6: 1,065)", c.equal);
    }
    // (lane n20) the vertical aim with the shots' velocities (SaveFireMessage's m_228): lane n6's 110 misses were the
    // updates after a shot
    // (lane n20) the shots counter and the health bytes (fields 18-22: the kill record's two Hits and the death)
    assert!(all.get(&32).is_some_and(|c| c.equal >= 226), "field 32: lane n20 held 226");
    for id in 18u8..=22 {
        let c = all.get(&id).expect("the health fields");
        assert!(c.equal >= 6 && c.missed <= 3, "field {id}: equal {} missed {} (lane n20: 6 / 3)", c.equal, c.missed);
    }
    // (lane n20) the current item and its fire mode from the kit (few changes on the records: every one made)
    for (id, n) in [(26u8, 4usize), (27, 2)] {
        let c = all.get(&id).expect("the kit's fields");
        assert!(c.equal >= n && c.missed == 0, "field {id}: equal {} missed {} (lane n20: {n} / 0)", c.equal, c.missed);
    }
    if let Some(c) = all.get(&31) {
        assert!(c.equal >= 1282, "field 31: equal {} (lane n20: 1,282)", c.equal);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn obj_of(obj: &[u8], id: u8) -> Vec<u8> {
    let f = lan::local::COMPUTED.iter().find(|f| f.id == id).unwrap();
    obj[f.offset..f.offset + f.size].to_vec()
}
