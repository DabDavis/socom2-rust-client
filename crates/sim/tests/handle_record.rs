//! Lane aibody5: `sim::handle::handle_event` (HandleEvent, OVL2 0x5F95D0) held to socom-port lane sense5's `[sn] H`
//! lines (every HandleEvent and its answer) with the AI as the `[sn] e` line before it shows it (team, top state, its
//! own event -- aged by the frame's dT, the `[sn] P b` line's -- and place), the event as the frame's `[sn] Q` lists
//! hold it, the owner's team and type from the `[sn] E` lines, M51's AI maps (GetLocation, CanSeePoint) and
//! mission.rdr's ambient_noise. What the records do not carry -- whether the AI's target is gone, the game's draws --
//! is enumerated: an answer counts as decided only when it is the same for a target gone and held and for the
//! smallest and largest draw; a call reaching an arm not written (refused) is counted by its reason.
//! Negative controls: the own event's order ignored, and CanSeePoint taken as always seen.
//!
//! SOCOM_HEAR_RECS (colon-separated record dirs; default ~/.cache/socom-sense/sn5-meet6A:sn5-shoot).
use sim::aievent::{self, Event, Range};
use sim::handle::{self, Ai, Owner, World};
use sim::record::hexf;
use sim::sight::{self, SeePoint};
use std::collections::{BTreeMap, HashMap};

struct W<'a> {
    maps: &'a sim::aimap::AiMaps,
    pos: [f32; 3],
    ambient: f32,
    gone: bool,
    draw: i32,
    always_see: bool,
}

impl World for W<'_> {
    fn known(&self, pos: [f32; 3]) -> bool {
        self.maps.location(pos).is_some()
    }
    fn in_cone(&self, _: [f32; 3]) -> Result<bool, String> {
        Err("the view cone (not in the record)".into())
    }
    fn line_chance(&self, _: [f32; 3]) -> Result<f32, String> {
        Err("the line chance".into())
    }
    fn see_point(&self, pos: [f32; 3], range_sq: f32) -> Result<SeePoint, String> {
        if self.always_see {
            return Ok(SeePoint::Yes);
        }
        Ok(sight::can_see_point(self.maps, self.pos, pos, range_sq * self.ambient))
    }
    fn target_gone(&self, _: f32) -> Result<bool, String> {
        Ok(self.gone)
    }
    // (lane aibody15) the comrade's shot's own event: its place and draw do not move the answer (taken either way)
    fn comrade(&self, _: u32) -> Result<handle::Comrade, String> {
        Ok(handle::Comrade::NotSeal)
    }
    fn rand(&mut self) -> i32 {
        self.draw
    }
}

fn ev9(t: &[&str]) -> Option<Event> {
    Some(Event {
        id: t[0].parse().ok()?,
        ty: t[1].parse().ok()?,
        owner: t[2].parse::<i32>().ok()? as u32,
        duration: hexf(t[3])?,
        range_sq: Range::Exact(hexf(t[4])?),
        visible: t[5] == "1",
        pos: [hexf(t[6])?, hexf(t[7])?, hexf(t[8])?],
        userdata: None,
    })
}

fn list(t: &[&str], at: usize) -> Option<(Vec<Event>, usize)> {
    let n: usize = t.get(at + 1)?.parse().ok()?;
    let mut v = vec![];
    for k in 0..n {
        v.push(ev9(&t[at + 2 + 9 * k..at + 11 + 9 * k])?);
    }
    Some((v, at + 2 + 9 * n))
}

/// The answer over the unknowns: Ok(Some(answer)) decided, Ok(None) it depends on them, Err a refusal.
fn judge(ai: &Ai, ev: &Event, owner: Option<Owner>, dist: f32, maps: &sim::aimap::AiMaps, ambient: f32, always_see: bool) -> Result<Option<bool>, String> {
    let mut ans = None;
    for gone in [true, false] {
        for draw in [0, 0x7FFF_FFFF] {
            let mut w = W { maps, pos: ai.pos, ambient, gone, draw, always_see };
            let o = handle::handle_event(ai, ev, false, owner, dist, &mut w)?;
            match ans {
                None => ans = Some(o.taken),
                Some(a) if a != o.taken => return Ok(None),
                _ => {}
            }
        }
    }
    Ok(ans)
}

#[test]
fn handle_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_HEAR_RECS").unwrap_or(format!("{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let mission = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
        .expect("mission.rdr");
    let ambient = handle::ambient_noise(&mission);
    println!("m51 ambient_noise {ambient}");
    let mut any = false;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        any = true;
        let log = String::from_utf8_lossy(&log);
        let mut ents: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut events: HashMap<u32, Event> = HashMap::new();
        let mut dt = 0.0f32;
        let mut cur: Option<Ai> = None;
        let (mut calls, mut decided, mut agree, mut neg_order, mut neg_see) = (0, 0, 0, 0, 0);
        let mut by_kind: BTreeMap<(u8, bool), (u32, u32, u32)> = BTreeMap::new();
        let mut refused: BTreeMap<String, u32> = BTreeMap::new();
        let mut miss: Vec<String> = vec![];
        for line in log.lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            if t.len() < 3 || t[0] != "[sn]" {
                continue;
            }
            match t[1] {
                "E" if t.len() > 7 => {
                    if let (Ok(id), Ok(ty), Ok(team)) = (t[2].parse(), t[3].parse(), u32::from_str_radix(t[7], 16)) {
                        ents.insert(id, (ty, team));
                    }
                }
                "P" if t[2] == "b" => dt = hexf(t[3]).unwrap(),
                "Q" => {
                    let (i, at) = list(&t, 3).expect("Q");
                    let (p, _) = list(&t, at).expect("Q p");
                    events.clear();
                    for e in i.into_iter().chain(p) {
                        events.insert(e.id, e);
                    }
                }
                "e" => {
                    let w = |i: usize| t[i].parse::<u32>().unwrap();
                    let (id, index, team) = (w(2), w(4), w(5));
                    let state: i32 = t[11].parse().unwrap();
                    let oty: u8 = t[12].parse().unwrap();
                    let mut odur = hexf(t[13]).unwrap();
                    if odur != aievent::NO_EXPIRE {
                        odur -= dt;
                    }
                    let pos = [hexf(t[14]).unwrap(), hexf(t[15]).unwrap(), hexf(t[16]).unwrap()];
                    cur = Some(Ai {
                        id,
                        index,
                        team,
                        mode4: false,
                        navy: team & 2 != 0,
                        pos,
                        own: (oty, odur),
                        top: (state >= 0).then_some(state),
                        band: 0,
                        bit16: false,
                        bit17: false,
                    });
                }
                "H" => {
                    let w = |i: usize| t[i].parse::<i64>().unwrap();
                    let (ai_id, id, ty, owner) = (w(2) as u32, w(3) as u32, w(4) as u8, w(5) as i32 as u32);
                    let dist = hexf(t[6]).unwrap();
                    let r = t[8] == "1";
                    let ai = cur.expect("an H line outside EventTick");
                    assert_eq!(ai.id, ai_id);
                    calls += 1;
                    let Some(ev) = events.get(&id).cloned() else {
                        *refused.entry("the event not in the frame's Q lists (made after them)".into()).or_default() += 1;
                        continue;
                    };
                    assert_eq!(ev.ty, ty, "{dir}: event {id}'s kind");
                    let own = if owner == u32::MAX {
                        None
                    } else {
                        match ents.get(&owner) {
                            Some(&(ety, team)) => Some(Owner { team, seal: ety == 2, player: false }),
                            None => {
                                *refused.entry("the owner's entity not in the E lines".into()).or_default() += 1;
                                continue;
                            }
                        }
                    };
                    let comrade = own.is_some_and(|o| o.team & ai.team != 0);
                    let k = by_kind.entry((ty, comrade)).or_default();
                    k.0 += 1;
                    match judge(&ai, &ev, own, dist, &maps, ambient, false) {
                        Err(e) => {
                            let e = e.split(" -- ").next().unwrap().to_string();
                            *refused.entry(e).or_default() += 1;
                        }
                        Ok(None) => *refused.entry("depends on the target's sighting time or a draw".into()).or_default() += 1,
                        Ok(Some(a)) => {
                            decided += 1;
                            k.1 += 1;
                            if a == r {
                                agree += 1;
                                k.2 += 1;
                            } else if miss.len() < 10 {
                                miss.push(format!("ai {ai_id} (team {:#x}, own {:?}, top {:?}): event {id} kind {ty} owner {owner} comrade {comrade}: ours {a}, the game's {r}", ai.team, ai.own, ai.top));
                            }
                            // controls: the order ignored; CanSeePoint always seen
                            let mut a2 = ai;
                            a2.own = (0, 0.0);
                            if let Ok(Some(b)) = judge(&a2, &ev, own, dist, &maps, ambient, false)
                                && b != r
                            {
                                neg_order += 1;
                            }
                            if let Ok(Some(b)) = judge(&ai, &ev, own, dist, &maps, ambient, true)
                                && b != r
                            {
                                neg_see += 1;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        println!("{dir}: {calls} HandleEvent calls, {decided} decided from the record, {agree} agree; controls: the order ignored differs on {neg_order}, CanSeePoint always seen on {neg_see}");
        for ((ty, c), (n, d, a)) in &by_kind {
            println!("  kind {ty:2} {}: {n} calls, {d} decided, {a} agree", if *c { "comrade's" } else { "enemy's  " });
        }
        for (e, n) in &refused {
            println!("  not decided {n}: {e}");
        }
        for m in &miss {
            println!("  {m}");
        }
        assert!(calls > 0);
        assert_eq!(agree, decided, "{dir}: answers");
    }
    if !any {
        println!("SKIP: no records");
    }
}
