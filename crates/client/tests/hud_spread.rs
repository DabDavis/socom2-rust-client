//! Lane hud3: the kit's reticle spread computed (`client::hudret::Spread`: CZKit::TickReticule's offsets'
//! return, the movement's dilation and the constriction, CZKit::Recoil's knock and a shot's dilation) over
//! zweapon.rdr's TargetMods (`ui::equip::Weapon::target_mods`, by GetStance(true)), held to a port record's
//! `[hd] K` lines (socom-port `tools/hud_record.sh` since lane hud3: each line's dilation inputs after
//! ` in` -- the mover's velM, velR, m_60, the airborne bit, m_1350, the stance, m_burst_count, the turret).
//! The state is carried from the first line on; every later line's offsets, size, previous size, goal,
//! min and max are compared bit for bit. The selected item is the frame's `[sim] Wa` line's. The knock's
//! clamp needs the camera (GetZ of the aim point and the eye): not computed -- a knock's offsets are
//! taken from the record after the comparison (said). Negative control: the stance's mods ignored
//! (always STANCE_STAND's). `HUD_REC` the record (default ~/.cache/socom-hud/hd4).
use client::hudret::{Motion, Spread};

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or(f32::NAN)
}

struct K {
    frame: u32,
    dt: f32,
    s: Spread,
    m: Motion,
    stance: i32,
    burst: i32,
    eb8: bool,
}

fn parse(log: &str) -> Vec<K> {
    let mut out = vec![];
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] K ") else { continue };
        let t: Vec<&str> = r.split_ascii_whitespace().collect();
        let Some(i) = t.iter().position(|x| *x == "in") else { continue };
        let f = |k: usize| hexf(t[k]);
        let g = |k: usize| hexf(t[i + k]);
        out.push(K {
            frame: t[0].parse().unwrap(),
            dt: f(1),
            s: Spread {
                offset: [f(4), f(5)],
                retsize: f(6),
                prev_retsize: f(7),
                goal: f(8),
                min: f(9),
                max: f(10),
            },
            m: Motion {
                vel_m: [g(1), g(2), g(3)],
                vel_r: [g(4), g(5), g(6)],
                m_60: g(7),
                airborne: t[i + 8] == "1",
                m_1350: [g(9), g(10), g(11)],
            },
            stance: t[i + 12].parse().unwrap(),
            burst: t[i + 13].parse().unwrap(),
            eb8: t[i + 14] == "1",
        });
    }
    out
}

fn bits(s: &Spread) -> [u32; 7] {
    [s.offset[0], s.offset[1], s.retsize, s.prev_retsize, s.goal, s.min, s.max].map(f32::to_bits)
}

struct Run {
    lines: usize,
    shots: usize,
    differ: usize,
    skipped: usize,
    first: Vec<String>,
}

fn run(log: &str, wl: &ui::equip::Weapons, stance_mods: bool) -> Run {
    let rec = sim::record::parse(log);
    let ks = parse(log);
    // the selected item's id per frame (the kit after PreTick)
    let sel = |frame: u32| -> Option<i32> {
        let f = rec.frames.iter().find(|f| f.frame_number == frame)?;
        let k = f.kit[0].as_ref()?;
        let it = k.items.get(usize::try_from(k.selected).ok()?)?;
        Some(it.id)
    };
    let mut r = Run {
        lines: 0,
        shots: 0,
        differ: 0,
        skipped: 0,
        first: vec![],
    };
    let Some(k0) = ks.first() else { return r };
    let mut s = k0.s;
    for k in &ks[1..] {
        let id = sel(k.frame);
        let w = id.filter(|&i| i > 0).and_then(|i| wl.get(i as u8));
        let mods = w.map(|w| {
            &w.target_mods[if stance_mods && (0..=2).contains(&k.stance) {
                k.stance as usize
            } else {
                0
            }]
        });
        if k.eb8 || id.is_none() || (id.is_some_and(|i| i > 0) && w.is_none()) {
            // a turret's mover, or an item the list has not: not modelled -- the record's state taken
            r.skipped += 1;
            s = k.s;
            continue;
        }
        if k.dt < 0.0 {
            let (Some(w), Some(m)) = (w, mods) else {
                r.skipped += 1;
                s = k.s;
                continue;
            };
            s.recoil(w, m, k.burst, false, None);
            r.shots += 1;
        } else {
            s.tick(mods.map(|m| (m, ui::equip::id_type(w.unwrap().id))), &k.m, k.dt);
        }
        r.lines += 1;
        if bits(&s) != bits(&k.s) {
            r.differ += 1;
            if r.first.len() < 4 {
                r.first.push(format!(
                    "frame {} dT {} id {id:?} stance {}: ours {s:?} record {:?}",
                    k.frame, k.dt, k.stance, k.s
                ));
            }
        }
        if k.dt < 0.0 {
            // the knock's clamp is the camera's: the record's offsets carried on
            s.offset = k.s.offset;
        }
    }
    r
}

#[test]
fn hud_spread() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("HUD_REC").unwrap_or(format!("{home}/.cache/socom-hud/hd4"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
        assert_eq!(
            std::env::var("SIM_ALLOW_SKIP").as_deref(),
            Ok("1"),
            "hud_spread: no {dir}/run.log (SIM_ALLOW_SKIP=1 to skip)"
        );
        println!("SKIP: no {dir}/run.log");
        return;
    };
    let log = String::from_utf8_lossy(&log);
    let mut files = gamez::files::Files::new(disc);
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").unwrap()).unwrap()).unwrap());
    let r = run(&log, &wl, true);
    println!(
        "{dir}: {} K lines computed ({} shots, {} skipped), {} differ; {:#?}",
        r.lines, r.shots, r.skipped, r.differ, r.first
    );
    let n = run(&log, &wl, false);
    println!("negative control (STANCE_STAND's mods whatever the stance): {} differ", n.differ);
    assert!(r.lines > 0);
    assert_eq!(r.differ, 0);
    assert!(n.differ > 0);
}
