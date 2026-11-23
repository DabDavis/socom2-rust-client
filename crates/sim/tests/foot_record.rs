//! Lane aibody6: the player's footstep range (`sim::aievent::foot_range`, func_00550A80 at PrePostTick: the controller's
//! throttles, the speed, the ground's soil -- STEALTH_FACTOR --, theMission's stealth_noise, saturated) held to the
//! own event the `[sn] Q` lines list for the player (owner = the `[sim] S` id), from the player's `[sim]` phase lines of
//! frame BEFORE the Q line's (the AIs' EventTick in frame F reads the player's PrePostTick of F-1), phase `c`
//! (PostPreTick done: func_00550A80 is PrePostTick's first call, so it reads the throttles and m_velW the PostPreTick
//! left). The record does not name the ground polygon's material: with a polygon (the phase's m_last_altitude) the soil
//! counts as met when the range equals the computed one for SOME STEALTH_FACTOR the mission's materials hold; with none,
//! no soil term -- the speed and throttles are not free.
//! Negative controls: FOOT_NEG=1 the speed ignored (f = 0: the standing range); FOOT_OFS=0 (the Q line's own frame,
//! lane aibody6's reading: 4,292/4,932) and FOOT_PH=3 (the phase after PrePostTick: 4,286/4,920) part the moves' starts.
//!
//! **Held (lane aibody14)**: sn5-meet6A 3,271/3,271 and sn5-shoot 1,649/1,649 -- 4,920/4,920, moving 1,595/1,595. The
//! aibody6 misses (Q 3650's 0.0132 at a phase speed of 10.9) were the frame: the move starts one frame later than the
//! event read.
//!
//! SOCOM_FOOT_RECS (colon-separated; default ~/.cache/socom-sense/sn5-meet6A:sn5-shoot).

#[test]
fn foot_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_FOOT_RECS").unwrap_or(format!("{home}/.cache/socom-sense/sn5-meet6A:{home}/.cache/socom-sense/sn5-shoot"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let neg = std::env::var("FOOT_NEG").as_deref() == Ok("1");
    // the `[sim]` frame whose move the Q line's event holds, relative to the Q line's frame number
    let ofs: i64 = std::env::var("FOOT_OFS").ok().and_then(|v| v.parse().ok()).unwrap_or(-1);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut k = sim::aievent::Consts::new(&ovl.zsealetc).expect("the footstep's constants");
    let mission = files
        .open("run/sp/m51/readerm.zar")
        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
        .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create))
        .expect("mission.rdr");
    let sn = sim::aievent::stealth_noise(&mission);
    let mats = sim::material::Materials::load(&mut files, "m51", None).expect("materials.rdr");
    let mut soils: Vec<Option<f32>> = vec![None];
    for m in &mats.list {
        if !soils.contains(&Some(m.stealth_factor)) {
            soils.push(Some(m.stealth_factor));
        }
    }
    if neg {
        k.foot_speed = Some(0.0);
    }
    println!("m51: foot lo {} hi {} speed {:?} soil {:?}; stealth_noise {sn}; soils {soils:?}", k.foot_lo, k.foot_hi, k.foot_speed, k.foot_soil);
    let (mut n, mut met, mut moving, mut moving_met, mut any) = (0usize, 0usize, 0usize, 0usize, false);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        any = true;
        let log = String::from_utf8_lossy(&log);
        // the player: the one SEAL (`[sn] E` type 2) with no AI hearing lines (`[sn] e <id>`)
        let ids = |pfx: &str, ty: Option<&str>| -> std::collections::BTreeSet<u32> {
            log.lines()
                .filter_map(|l| l.strip_prefix(pfx))
                .filter_map(|r| {
                    let t: Vec<&str> = r.split_whitespace().collect();
                    (ty.is_none() || t.get(1).copied() == ty).then(|| t.first()?.parse().ok()).flatten()
                })
                .collect()
        };
        let seals = ids("[sn] E ", Some("2"));
        let ais = ids("[sn] e ", None);
        let cand: Vec<u32> = seals.difference(&ais).copied().collect();
        assert_eq!(cand.len(), 1, "{dir}: the player not found alone: {cand:?}");
        let player = cand[0];
        let rec = sim::record::parse(&log);
        let by_n: std::collections::HashMap<usize, &sim::record::Frame> = rec.frames.iter().map(|f| (f.frame_number as usize, f)).collect();
        let (mut dn, mut dm) = (0, 0);
        for l in log.lines() {
            let Some(r) = l.strip_prefix("[sn] Q ") else { continue };
            let t: Vec<&str> = r.split_whitespace().collect();
            let Ok(fno) = t[0].parse::<usize>() else { continue };
            let Some(i) = t.iter().position(|w| *w == "p") else { continue };
            let e = &t[i + 2..];
            let Some(rsq) = (0..e.len().saturating_sub(8)).step_by(9).find(|&j| e[j + 2] == player.to_string()).and_then(|j| sim::record::hexf(e[j + 4])) else { continue };
            // the frame's last phase (PrePostTick's move done): the `e` line's, else the latest one recorded
            let Some(f) = by_n.get(&((fno as i64 + ofs) as usize)) else { continue };
            // phase `c` (PostPreTick done): what PrePostTick's first call reads (FOOT_PH another phase, the control)
            let php: usize = std::env::var("FOOT_PH").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
            let Some(ph) = f.phases[php].as_ref() else { continue };
            let Some(thr) = ph.thr else { continue };
            n += 1;
            dn += 1;
            let mv = !(thr[0].abs() + thr[1].abs() <= 0.0);
            if mv {
                moving += 1;
            }
            // no ground polygon: no soil term; else some material's STEALTH_FACTOR (0.5 one with none)
            let ok = soils.iter().filter(|s| s.is_some() == ph.alt_poly).any(|&s| sim::aievent::foot_range(&k, [thr[0], thr[1]], ph.vel_w, s, false, sn).is_ok_and(|r| (r * r).to_bits() == rsq.to_bits()));
            if ok {
                met += 1;
                dm += 1;
                if mv {
                    moving_met += 1;
                }
            } else if n - met <= 5 || (std::env::var_os("FOOT_DUMP").is_some() && rsq > 1.0) {
                println!("  {dir} frame {fno}: the record's range {} (sq {rsq}), thr {thr:?} vel {:?}", rsq.sqrt(), ph.vel_w);
            }
        }
        println!("{dir}: player {player}, {dn} own events listed, {dm} met");
    }
    if !any {
        return;
    }
    println!("foot_record{}: {met}/{n} met ({moving_met}/{moving} moving)", if neg { " (FOOT_NEG: the speed ignored)" } else { "" });
    if neg {
        assert!(met < n, "the control parts nothing");
    } else {
        assert!(n > 0 && moving > 0);
        assert_eq!(met, n);
    }
}
