//! Lane hud5: the team panel's health bars and satchel dots (`client::hudteam`, CTeamNames' Init / Tick
//! with CHealthBar's Update / Tick, CHUD::Tick's SetElemsTrans fade through SetOpacity) held to hd6 (made
//! after the decomp's fix of the panel's devirtualised Tick): each tick's rows from the `[hd] H` line
//! (m_health, the satchel's HasItemWithAmmo(152)), the dT from the `[hd] C` line before it, and every bar
//! and dot leaf the record draws (theHUD + 0x16b70 + 0x1d0 i: the bar's bitmaps at +0x30/+0xb0/+0x130;
//! the dots at 0x172b0 + 0x80 i) compared. Negative control: the panel not ticked (the port before the
//! fix: hd4's bars at (0, 0)). `HUD_REC` the record (default ~/.cache/socom-hud/hd6).
use client::hudteam::{Row, Team};

fn which(off: u64) -> Option<(usize, usize)> {
    for i in 0..4u64 {
        let bar = 0x16b70 + 0x1d0 * i;
        for (k, d) in [0x30u64, 0xb0, 0x130].iter().enumerate() {
            if off == bar + d {
                return Some((i as usize, k));
            }
        }
        if off == 0x172b0 + 0x80 * i {
            return Some((i as usize, 3));
        }
    }
    None
}

fn run(log: &str, ticked: bool) -> (usize, usize, Option<String>) {
    let mut team = Team::init([true; 4], true);
    let (mut n, mut bad, mut first) = (0, 0, None);
    let mut dt = 0.0f32;
    let mut fade = 0.0f32;
    let mut obj = None;
    let mut started = false;
    for l in log.lines() {
        let Some(r) = l.strip_prefix("[hd] ") else { continue };
        let t: Vec<&str> = r.split_ascii_whitespace().collect();
        match t[0] {
            "C" => dt = f32::from_bits(u32::from_str_radix(t[2], 16).unwrap()),
            "H" => {
                started = true;
                let mut rows = [None; 4];
                for i in 0..4 {
                    if t[2 + 2 * i] != "-" {
                        rows[i] = Some(Row {
                            seal: i,
                            health: f32::from_bits(u32::from_str_radix(t[2 + 2 * i], 16).unwrap()),
                            satchel: t[3 + 2 * i] == "1",
                        });
                    }
                }
                if ticked {
                    team.tick(&rows, dt);
                }
                // SetElemsTrans' fade-in (CHUD::Tick, after the panel's Tick)
                if fade >= 0.0 {
                    fade += dt;
                    let f = if fade <= 1.0 {
                        0.0
                    } else if fade < 1.5 {
                        2.0 * (fade - 1.0)
                    } else {
                        1.0
                    };
                    team.set_opacity(f);
                    if fade > 1.5 {
                        fade = -1.0;
                    }
                }
            }
            "o" => obj = (t[1] == "h").then(|| u64::from_str_radix(t[2], 16).ok()).flatten().and_then(which),
            "b" if started => {
                let Some((i, k)) = obj else { continue };
                let mut it = r.split_ascii_whitespace();
                it.next();
                let Some(ui::hud::Leaf::Bitmap {
                    on,
                    flags,
                    x,
                    y,
                    w,
                    h,
                    prim,
                    rgb,
                    uv,
                    texture,
                    ..
                }) = ui::hud::parse("b", &mut it, l)
                else {
                    continue;
                };
                let m = if k < 3 { team.bars[i].bm[k].leaf() } else { team.dots[i].leaf() };
                let ui::hud::Leaf::Bitmap {
                    on: mo,
                    flags: mf,
                    x: mx,
                    y: my,
                    w: mw,
                    h: mh,
                    prim: mp,
                    rgb: mr,
                    uv: mu,
                    texture: mt,
                    ..
                } = &m
                else {
                    unreachable!()
                };
                n += 1;
                let a = format!("{mo} {:x} {mx} {my} {mw} {mh} {mp:x} {mr:?} {mu:?} {mt:?}", mf & 0x4c);
                let b = format!("{on} {:x} {x} {y} {w} {h} {prim:x} {rgb:?} {uv:?} {texture:?}", flags & 0x4c);
                if a != b {
                    bad += 1;
                    if first.is_none() {
                        first = Some(format!("row {i} part {k}:\n model {a}\n rec   {b}"));
                    }
                }
            }
            _ => {}
        }
    }
    (n, bad, first)
}

#[test]
fn hud_team() {
    let dir = std::env::var("HUD_REC").unwrap_or_else(|_| format!("{}/.cache/socom-hud/hd6", std::env::var("HOME").unwrap()));
    let p = format!("{dir}/run.log");
    if !gamez::runlog::exists(&p) {
        eprintln!("skipped: no record at {p}");
        return;
    }
    let log = String::from_utf8_lossy(&gamez::runlog::read(&p).unwrap()).into_owned();
    let (n, bad, first) = run(&log, true);
    eprintln!("team panel: {n} leaves compared, {bad} differ");
    if let Some(f) = &first {
        eprintln!("first: {f}");
    }
    assert!(n > 0);
    assert_eq!(bad, 0);
    let (n2, bad2, _) = run(&log, false);
    eprintln!("control (the panel not ticked): {n2} leaves, {bad2} differ");
    assert!(bad2 > 0);
}
