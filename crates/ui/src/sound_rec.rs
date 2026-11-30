//! (lane snd5) The front end's sound held to the port's record: a run with `PLAT_ZANIM_TRACE=4`
//! and `PLAT_SND_TRACE=1` (its `[fe]`, `[ui] screen` and `[snd]` lines up to the mission's dlgLoad),
//! the front end replayed over it from the boot (each frame's dT and pad the record's, as
//! `replay::run`) with its sound (`crate::sound`) going to a `snd::Server` mixed to each frame's
//! first field -- the calls compared with the port's call for call, by the record frame each falls
//! in (a frame spans fields on the port's virtual clock: a call's field is the record's clock, not
//! the front end's), and the mix made again (each call at its field: the port's where the calls
//! agree, else its frame's first) to compare with the port's `PLAT_SND_WAV`. The port's disc reads
//! through 989SND (54/56: util_sonyio's, not sound) are counted, not compared.
use std::sync::{Arc, Mutex};

use snd::trace::Rec;

use crate::fe::Frontend;

/// What a run found: the report's text, the counts, the mix.
pub struct Run {
    pub text: String,
    pub port_calls: usize,
    pub calls: usize,
    pub equal: usize,
    pub samples: Vec<i16>,
    /// The mission's start: the port's calls, ours, how many lead equal.
    pub mission: (usize, usize, usize),
}

/// The port's `[snd]` calls, each with the record frame it falls in (the next `[fe] F` line's).
fn port_calls(log: &str) -> Vec<(usize, Rec)> {
    let mut out = vec![];
    let mut pending: Vec<Rec> = vec![];
    let mut frame = 0usize;
    let mut chunk = String::new();
    let flush = |chunk: &mut String, pending: &mut Vec<Rec>| {
        if !chunk.is_empty() {
            pending.extend(snd::trace::parse(chunk).expect("[snd] lines").into_iter().filter(|r| !matches!(r, Rec::Mix { .. })));
            chunk.clear();
        }
    };
    for l in log.lines() {
        if l.starts_with("[snd] ") {
            if l.split(' ').nth(2) == Some("V") {
                continue;
            }
            chunk.push_str(l);
            chunk.push('\n');
        } else if l.starts_with("[fe] F ") {
            flush(&mut chunk, &mut pending);
            out.extend(pending.drain(..).map(|r| (frame, r)));
            frame += 1;
        }
    }
    flush(&mut chunk, &mut pending);
    out.extend(pending.drain(..).map(|r| (frame, r)));
    out
}

fn set_field(r: &mut Rec, f: u32) {
    match r {
        Rec::Cmd { field, .. } | Rec::LoadLoc { field, .. } | Rec::LoadName { field, .. } | Rec::Mix { field } => *field = f,
    }
}

/// The front end replayed over the record `log` with its sound (see the module's doc).
pub fn run(log: &str, mission_trace: Option<&str>, open: &dyn Fn() -> Option<gamez::files::Files>) -> Run {
    let frames = crate::fe::record::parse(log);
    // the game's disc reads while streaming is on (util_sonyio's StreamSafeCdRead 56 and the
    // idle test 54) go through 989SND but are not sound: counted, not compared
    let all = port_calls(log);
    let reads = all.iter().filter(|(_, r)| matches!(r, Rec::Cmd { no: 54 | 56, .. })).count();
    let port: Vec<(usize, Rec)> = all.into_iter().filter(|(_, r)| !matches!(r, Rec::Cmd { no: 54 | 56, .. })).collect();
    let mut fe = Frontend::from_disc(open).expect("the front end's data");
    let iso = open().expect("the disc").disc;
    let server = Arc::new(Mutex::new(snd::Server::new(iso)));
    let mut files = open().unwrap();
    let mut sounds = crate::sound::Sounds::new(Box::new(server.clone()), &mut files);
    sounds.game.logging = true;
    // the boot's (CSnd::Init, the tuners, CMenuState::Init): frame 0, before the first screen's scripts
    sounds.game.field = 0;
    sounds.boot();
    fe.s.sound = Some(Box::new(sounds));
    // replay::run's loop from the boot: the first screen's load and the same frame's tick, then each
    // frame with the record's dT and pad, lodLevel from the frame before's procTime
    let mut last = 0usize;
    let mut scratch = vec![];
    for (i, f) in frames.iter().enumerate() {
        if let Some(s) = &mut fe.s.sound {
            s.game.field = i as u32;
        }
        // the live server mixed to the frame's first field (the field the frame before ended on),
        // so its voices end and its handles are made as the port's
        let start = if i == 0 { 5 } else { frames[i - 1].field };
        server.lock().unwrap().mix_to(snd::trace::field_sample(start), &mut scratch);
        scratch.clear();
        if i > 0
            && let Some(t) = frames[i - 1].proc_time
        {
            fe.dynamic_lod(t);
        }
        if i == 0 {
            fe.frame = 0;
            fe.load(b"dlgIntroScreen.rdr");
            fe.render();
        }
        fe.tick(f.dt, &f.pad);
        if let Some((_, v)) = f.valves.iter().find(|(n, _)| n == "mc_changed_slot") {
            let x = fe.z.valve_create(b"mc_changed_slot", 1);
            fe.z.valves[x].value = *v;
        }
        last = i;
        if fe.outcome.is_some() {
            break;
        }
    }
    // the mission's start (after DEPLOY): against the port's calls from the record's last field up
    // to CSnd::Open's headset stream (54/56 left out)
    let mut mission = (0usize, 0usize, 0usize, None);
    if let (Some(t), Some(crate::fe::Outcome::Deploy { mission: Some(db), .. })) = (mission_trace, fe.outcome.clone()) {
        let s = fe.s.sound.as_mut().unwrap();
        let from = s.game.log.len();
        s.game.field = u32::MAX;
        s.mission_start(&String::from_utf8_lossy(&db).to_ascii_lowercase());
        let ours: Vec<Rec> = s.game.log[from..].to_vec();
        let end_field = frames.get(last).map_or(0, |f| f.field);
        let mut port: Vec<Rec> = vec![];
        for r in snd::trace::parse(t).expect("[snd] lines") {
            if r.field() <= end_field || matches!(r, Rec::Mix { .. } | Rec::Cmd { no: 54 | 56, .. }) {
                continue;
            }
            let stop = matches!(&r, Rec::Cmd { no: 76, words, .. } if words.get(1) == Some(&0));
            port.push(r);
            if stop {
                break;
            }
        }
        let kk = |r: &Rec| (snd::game::key(r).map(|(_, n, w)| (n, w)), snd::game::result(r));
        let eq = port.iter().zip(&ours).take_while(|(a, b)| kk(a) == kk(b)).count();
        let first = (eq < port.len().max(ours.len())).then(|| (port.get(eq).cloned(), ours.get(eq).cloned()));
        mission = (port.len(), ours.len(), eq, first);
    }
    let snd = fe.s.sound.take().unwrap();
    let ours: Vec<(usize, Rec)> = snd.game.log.iter().filter(|r| r.field() != u32::MAX).map(|r| (r.field() as usize, r.clone())).collect();
    let mut text = String::new();
    use std::fmt::Write;
    // compared by frame: (frame, key, result)
    let k = |(fr, r): &(usize, Rec)| (*fr, snd::game::key(r).map(|(_, n, w)| (n, w)), snd::game::result(r));
    let n = port.len().max(ours.len());
    let mut equal = 0;
    let mut first = None;
    for i in 0..n {
        match (port.get(i), ours.get(i)) {
            (Some(p), Some(o)) if k(p) == k(o) => equal += 1,
            _ => {
                first = Some(i);
                break;
            }
        }
    }
    let _ = writeln!(text, "the port's disc reads through 989SND (54/56), not compared: {reads}");
    let _ = writeln!(text, "front end: {} record frames replayed (to {}), {} port calls, {} ours; {} lead equal (frame, command, words, result)", frames.len(), last, port.len(), ours.len(), equal);
    let fmt = |c: Option<&(usize, Rec)>| match c {
        Some((fr, r)) => format!("frame {fr} (field {}): {:?}", r.field(), r),
        None => "(none)".into(),
    };
    if let Some(i) = first {
        let show: usize = std::env::var("SND_FE_SHOW").ok().and_then(|x| x.parse().ok()).unwrap_or(3);
        let _ = writeln!(text, "first difference at call {i}:");
        for j in i.saturating_sub(show)..(i + show).min(n) {
            let _ = writeln!(text, "  {j:5} port {}", fmt(port.get(j)));
            let _ = writeln!(text, "  {j:5} rust {}", fmt(ours.get(j)));
        }
    }
    // by kind: how many of each command each side made
    let mut kinds: std::collections::BTreeMap<i32, (usize, usize)> = Default::default();
    for (_, r) in &port {
        if let Some((_, no, _)) = snd::game::key(r) {
            kinds.entry(no).or_default().0 += 1;
        }
    }
    for (_, r) in &ours {
        if let Some((_, no, _)) = snd::game::key(r) {
            kinds.entry(no).or_default().1 += 1;
        }
    }
    if mission.0 > 0 {
        let _ = writeln!(text, "the mission's start: {} port calls, {} ours, {} lead equal (command, words, result)", mission.0, mission.1, mission.2);
        if let Some((p, o)) = &mission.3 {
            let _ = writeln!(text, "  first difference: port {p:?}\n                    rust {o:?}");
        }
    }
    let _ = writeln!(text, "by command (port/rust): {}", kinds.iter().map(|(k, (p, o))| format!("{k}:{p}/{o}")).collect::<Vec<_>>().join(" "));
    if !snd.game.refused.is_empty() || snd.refused > 0 {
        let _ = writeln!(text, "refused: {:?}, SOUND commands {}", snd.game.refused, snd.refused);
    }
    // the WAV: a fresh server driven by our calls, each at the port's field where it agrees, else
    // its frame's first field (the field the frame before ended on)
    let frame_field = |fr: usize| if fr == 0 { 5 } else { frames.get(fr - 1).map_or(0, |f| f.field) };
    let mut timed: Vec<Rec> = vec![];
    for (i, (fr, r)) in ours.iter().enumerate() {
        let mut r = r.clone();
        let f = match port.get(i) {
            Some(p) if k(p) == k(&(*fr, r.clone())) => p.1.field(),
            _ => frame_field(*fr),
        };
        set_field(&mut r, f.max(timed.last().map_or(0, |x: &Rec| x.field())));
        timed.push(r);
    }
    let end = frames.get(last).map_or(0, |f| f.field);
    let mut recs = vec![];
    let mut at = 0;
    for f in 1..=end {
        recs.push(Rec::Mix { field: f });
        while at < timed.len() && timed[at].field() <= f {
            recs.push(timed[at].clone());
            at += 1;
        }
    }
    let mut fresh = snd::Server::new(open().unwrap().disc);
    let out = snd::replay(&mut fresh, &recs).expect("989SND.IRX's tables");
    Run { text, port_calls: port.len(), calls: ours.len(), equal, samples: out.samples, mission: (mission.0, mission.1, mission.2) }
}
