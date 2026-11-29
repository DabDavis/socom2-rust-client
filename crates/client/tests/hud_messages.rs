//! Lane hud2: the mission's message queues (`client::hudmsg`, fts_message.cpp's C2DMessage_Q) held to a
//! port record (socom-port `tools/hud_record.sh`, the `[hd] M` lines -- every Add_Message, its queue,
//! kind, centring, time, scale and text -- and on traced frames each queue's `[hd] Q` line, its
//! backgrounds' and lines' leaves after it). The three queues are made as CHUD::Init makes them (Init
//! over messages.rdr / small_messages.rdr / subtitles.rdr), the record's adds put in at their frames,
//! ticked (C2DMessage_Q::Tick: virtual in r0001 -- lane hud5, decomp 017fac6c2) and drawn: every leaf
//! compared field for field. (lane hud6) The queues' On / Off every frame from the record's `[hd] N` /
//! `[hd] T` lines (`client::hud::Hud::on` / `off` / `owner_died`'s rules), held to its `[hd] Q` draws.
//! Negative control: the queues never ticked (what the port's records before 017fac6c2 show). `HUD_REC`
//! the record (default ~/.cache/socom-hud/hd6; hd1-hd5 were recorded with the devirtualised tick).
use client::hudmsg::Queue;
use std::collections::BTreeMap;
use ui::hud::Leaf;

/// The queues by their offset in theMission (the host's: m_messages, m_messages3, m_messages2).
const QUEUES: [(u64, &str); 3] = [(0x1c0, "messages.rdr"), (0xb80, "small_messages.rdr"), (0x6a0, "subtitles.rdr")];

struct Add {
    queue: u64,
    ty: usize,
    centered: bool,
    time: i32,
    scale: f32,
    text: Vec<u8>,
}

fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'x') {
            out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap());
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// A traced frame's queues: each queue's leaves (backgrounds, then lines) in draw order.
type QFrame = BTreeMap<u64, Vec<Leaf>>;

/// A `[hd] N` (CHUD::On / Off) or `[hd] T` (after CHUD::Tick: data_00408F08 before, after) line.
enum Ev {
    On,
    Off,
    Ticked(bool, bool),
}

fn parse(log: &str) -> (BTreeMap<u32, Vec<Add>>, BTreeMap<u32, QFrame>, BTreeMap<u32, Vec<Ev>>) {
    let mut evs: BTreeMap<u32, Vec<Ev>> = BTreeMap::new();
    let mut pending = vec![];
    let mut adds: BTreeMap<u32, Vec<Add>> = BTreeMap::new();
    let mut frames: BTreeMap<u32, QFrame> = BTreeMap::new();
    let mut cur: Option<u32> = None;
    let mut q: Option<u64> = None;
    let mut heap = false;
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let mut it = r.split_ascii_whitespace();
        let kind = it.next().unwrap_or("");
        match kind {
            "F" => {
                cur = it.next().and_then(|x| x.parse().ok());
                q = None;
                if let Some(c) = cur {
                    frames.entry(c).or_default();
                }
            }
            "M" => {
                let f: u32 = it.next().unwrap().parse().unwrap();
                let queue = u64::from_str_radix(it.next().unwrap(), 16).unwrap();
                let ty = it.next().unwrap().parse().unwrap();
                let centered = it.next().unwrap() == "1";
                let time = it.next().unwrap().parse().unwrap();
                let scale = f32::from_bits(u32::from_str_radix(it.next().unwrap(), 16).unwrap());
                let t = &r[r.find('"').unwrap() + 1..r.len() - 1];
                adds.entry(f).or_default().push(Add {
                    queue,
                    ty,
                    centered,
                    time,
                    scale,
                    text: unescape(t),
                });
            }
            "Q" => {
                q = Some(u64::from_str_radix(it.next().unwrap(), 16).unwrap());
                if let (Some(c), Some(q)) = (cur, q) {
                    frames.get_mut(&c).unwrap().insert(q, vec![]);
                }
            }
            "P" => q = None,
            // keyed by the CHUD::Tick they come before: `[hd] T n` is the tick of our sim frame n - 1 (the
            // record's frame counter, one past the sim's) -- an On / Off between T n-1 and T n comes before it
            // (zVid's counter does not step with the ticks: the mission cameras' Off is numbered 2716, no
            // Tick is, and CleanupCamera's On 2749 comes before Tick 2749)
            "N" => {
                let t: Vec<&str> = it.collect();
                pending.push(if t[1] == "1" { Ev::On } else { Ev::Off });
            }
            "T" => {
                let t: Vec<&str> = it.collect();
                let f: u32 = t[0].parse().unwrap();
                let e = evs.entry(f - 1).or_default();
                e.append(&mut pending);
                e.push(Ev::Ticked(t[1] == "1", t[2] == "1"));
            }
            _ => match ui::hud::parse(kind, &mut it, l) {
                // a queue's leaves: its backgrounds (theMission's) and its lines (the heap's)
                Some(Leaf::Obj { space, off }) => {
                    if let Some(qq) = q {
                        // a line is a heap object -- `o a`, or `o h` when the allocator placed it within
                        // the trace's window past theHUD
                        let mine = space != b'm' || (off > qq && off < qq + 0x4e0);
                        if !mine {
                            q = None;
                        }
                        heap = space != b'm';
                    }
                }
                Some(Leaf::Phase(_)) | None => {}
                Some(leaf) => {
                    // a heap object after the backgrounds is a line only while strings follow (the
                    // ammo's backing, a heap C2DBitmap, comes after the queues)
                    if heap && !matches!(leaf, Leaf::Str { .. }) {
                        q = None;
                    }
                    if let (Some(c), Some(qq)) = (cur, q) {
                        frames.get_mut(&c).unwrap().get_mut(&qq).unwrap().push(leaf);
                    }
                }
            },
        }
    }
    (adds, frames, evs)
}

fn same(a: &Leaf, b: &Leaf) -> bool {
    let bits = |x: &[f32]| x.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    match (a, b) {
        (
            Leaf::Poly {
                on,
                flags,
                prim,
                rgb,
                uv,
                vertex,
                texture,
            },
            Leaf::Poly {
                on: o2,
                flags: f2,
                prim: p2,
                rgb: r2,
                uv: u2,
                vertex: v2,
                texture: t2,
            },
        ) => {
            (
                on,
                flags & 0x4C,
                prim,
                bits(rgb.as_flattened()),
                bits(uv.as_flattened()),
                bits(vertex.as_flattened()),
                texture,
            ) == (
                o2,
                f2 & 0x4C,
                p2,
                bits(r2.as_flattened()),
                bits(u2.as_flattened()),
                bits(v2.as_flattened()),
                t2,
            )
        }
        (
            Leaf::Str {
                on,
                flags,
                num_chars,
                font,
                pos,
                scale,
                scale2,
                off,
                color,
                centered,
                first_char,
                charwidth: _,
                length,
                text,
                ..
            },
            Leaf::Str {
                on: o2,
                flags: f2,
                num_chars: n2,
                font: fo2,
                pos: p2,
                scale: s2,
                scale2: ss2,
                off: of2,
                color: c2,
                centered: ce2,
                first_char: fc2,
                length: l2,
                text: t2,
                ..
            },
        ) => {
            (
                on,
                flags & 0x4C,
                num_chars,
                font,
                bits(pos),
                bits(&[*scale, *scale2]),
                bits(off),
                bits(color),
                centered,
                first_char,
                length.to_bits(),
                text,
            ) == (
                o2,
                f2 & 0x4C,
                n2,
                fo2,
                bits(p2),
                bits(&[*s2, *ss2]),
                bits(of2),
                bits(c2),
                ce2,
                fc2,
                l2.to_bits(),
                t2,
            )
        }
        _ => false,
    }
}

struct Run {
    frames: usize,
    leaves: usize,
    differ: usize,
    on_differ: usize,
    lines_seen: usize,
    first: Vec<String>,
}

fn run(log: &str, ticked: bool, disc: iso::Iso) -> Run {
    let rec = sim::record::parse(log);
    let (adds, frames, evs) = parse(log);
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let _world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let assets = &eng.assets;
    let tex = |n: &[u8]| assets.find_texture(n).is_some();
    let arch = ui::assets::RdrArchives::front_end(&mut files);
    let fonts = arch.read("fonts.rdr").expect("fonts.rdr");
    let font = ui::font::Font::load(&fonts, b"font_text_01", &|_| None).expect("font_text_01");
    let translate = |s: &[u8]| s.to_vec();
    let mut qs: Vec<(u64, Queue)> = QUEUES
        .iter()
        .map(|(off, name)| {
            let mut q = Queue::default();
            let r = arch.read(name);
            assert!(r.is_some(), "{name}");
            q.init(&font, r.as_ref(), &tex);
            (*off, q)
        })
        .collect();
    let start = sim::play::mission_start(&rec).expect("the mission's first ticked frame");
    let mut out = Run {
        frames: 0,
        leaves: 0,
        differ: 0,
        on_differ: 0,
        lines_seen: 0,
        first: vec![],
    };
    let mut alive = false;
    for f in &rec.frames[start..] {
        for a in adds.get(&f.frame_number).map(|v| v.as_slice()).unwrap_or(&[]) {
            if let Some((_, q)) = qs.iter_mut().find(|(o, _)| *o == a.queue) {
                // the wrap's recursive calls are traced too: only depth-0 calls are put in here (their
                // text is a suffix of the call before, which made them)
                if q.depth == 0 {
                    q.add(&a.text, a.ty, a.centered, a.time, a.scale, &font, &translate).unwrap();
                }
            }
        }
        let r = frames.get(&(f.frame_number + 1));
        for (off, q) in qs.iter_mut() {
            // (lane hud6) CHUD::On / Off and the owner-died arm as the record's `[hd] N` / `[hd] T` lines
            // say they ran this frame (`client::hud::Hud::on` / `off` / `owner_died`'s rules: m_messages
            // on, m_messages3 on for a living owner; both off; the subtitles untouched) -- every frame,
            // where the record's `[hd] Q` draws are only every third
            if *off != 0x6a0 {
                for e in evs.get(&f.frame_number).map(|v| v.as_slice()).unwrap_or(&[]) {
                    match *e {
                        Ev::On if *off == 0x1c0 || alive => q.on = true,
                        Ev::On => {}
                        Ev::Off => q.on = false,
                        Ev::Ticked(b, a) => {
                            if b && !a {
                                q.on = false;
                            }
                        }
                    }
                }
            }
            // held to the record's draws: Draw's `[hd] Q` line comes before its IsOn test, so a queue
            // traced with no leaves is off
            if let Some(d) = r.and_then(|r| r.get(off))
                && d.is_empty() == q.on
            {
                out.on_differ += 1;
            }
            // CHUD::Tick's `theMission.m_messages.Tick(dT)` (C2DMessage_Q::Tick, virtual in r0001); the
            // control (`ticked` false) never ticks them -- the port's records before decomp 017fac6c2
            if ticked {
                q.tick(f.dt, &font);
            }
        }
        for e in evs.get(&f.frame_number).map(|v| v.as_slice()).unwrap_or(&[]) {
            if let Ev::Ticked(_, a) = *e {
                alive = a;
            }
        }
        let Some(r) = r else { continue };
        out.frames += 1;
        for (off, q) in qs.iter_mut() {
            let Some(theirs) = r.get(off).filter(|v| !v.is_empty()) else {
                continue;
            };
            let mut ours = vec![];
            q.draw("font_text_01", &mut ours);
            out.lines_seen += q.lines.len();
            if ours.len() != theirs.len() {
                out.differ += 1;
                if out.first.len() < 12 {
                    out.first.push(format!(
                        "frame {}: queue {off:x}: {} leaves ours, {} the record's; ours {ours:?} record {theirs:?}",
                        f.frame_number,
                        ours.len(),
                        theirs.len()
                    ));
                }
                continue;
            }
            for (a, b) in ours.iter().zip(theirs) {
                out.leaves += 1;
                if !same(a, b) {
                    out.differ += 1;
                    if out.first.len() < 12 {
                        out.first
                            .push(format!("frame {}: queue {off:x}: ours {a:?} record {b:?}", f.frame_number));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn hud_messages() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd6"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_messages: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    // (the MESSAGE command's text is GetString(10089) / GetString(10041): the mission's own table,
    // m51LOC.rdr in run/locale/states/m51loc.zar of M51.ZDB -- `hud_strings` holds it to the record's
    // adds; the replay here takes the adds' text as recorded)
    let r = run(&log, true, disc);
    println!(
        "{dir}: {} frames, {} leaves compared, {} differ, {} on/off differ, {} lines drawn; {:#?}",
        r.frames, r.leaves, r.differ, r.on_differ, r.lines_seen, r.first
    );
    let n = run(&log, false, oracle::disc().unwrap());
    println!(
        "negative control (the queues never ticked): {} leaves compared, {} differ",
        n.leaves, n.differ
    );
    assert!(r.frames > 0 && r.lines_seen > 0, "no message lines in the record");
    assert_eq!(r.differ, 0);
    assert_eq!(r.on_differ, 0);
    assert!(n.differ > 0, "the control should differ");
}

/// (lane hud3) The MESSAGE lines' text: GetString over the tables the mission has loaded (HudC, the
/// database's own -- `m51`, read out of the mission package -- and mission.rdr's ExtraStringTables) gives
/// each `[hd] M` add's text on m_messages; control: without the database's table the ids are unlocalised.
#[test]
fn hud_strings() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd6"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_strings: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut tables = ui::loc::Tables::default();
    tables.load(&mut files, "HudC", 0);
    let control = tables.string(10089).to_vec();
    tables.load(&mut files, "m51", 0);
    let z = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .expect("readerm.zar");
    let m = z
        .root
        .find(b"mission.rdr")
        .and_then(|k| z.fetch(k))
        .and_then(gamez::rdr::create)
        .expect("mission.rdr");
    let extra: Vec<String> = gamez::rdr::findtag(&m, b"ExtraStringTables")
        .and_then(|f| f.value())
        .map(|l| {
            l.items()
                .iter()
                .filter_map(|i| i.string())
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .collect()
        })
        .unwrap_or_default();
    for n in &extra {
        tables.load(&mut files, n, 0);
    }
    // the record's adds on m_messages (offset 1c0 in theMission), their text after the fields
    let adds: Vec<String> = log
        .lines()
        .filter_map(|l| l.strip_prefix("[hd] M "))
        .filter(|r| r.split_ascii_whitespace().nth(1) == Some("1c0"))
        .filter_map(|r| r.split_once(" \"").map(|(_, t)| t.trim_end_matches('"').to_string()))
        .collect();
    let ours = [tables.string(10089), tables.string(10041)].map(|b| String::from_utf8_lossy(b).into_owned());
    println!(
        "{dir}: extra tables {extra:?}; GetString 10089 {:?}, 10041 {:?}; the record's adds {adds:?}; control (HudC alone) {:?}",
        ours[0],
        ours[1],
        String::from_utf8_lossy(&control)
    );
    assert!(!adds.is_empty(), "no MESSAGE adds in the record");
    assert_eq!(adds, ours.to_vec());
    assert_eq!(control, b"(UNLOCALIZED)");
}
