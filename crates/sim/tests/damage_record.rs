//! Lane combat: a weapon's hit on a SEAL (`sim::damage`) held to the port's records cb-shoot-3 (the player kills walker 6) and cb-shoot-1 (socom-port lane combat:
//! `SIM=2 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5,6,7,23 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_AI_TRACE=1 PLAT_CB_TRACE=1
//! tools/sim_record.sh ~/.cache/socom-combat/cb-shoot-1 test/sim_combat_shoot.pad`; SOCOM_CB_REC overrides).
//!
//! Every `[cb] H` (OnWeaponHit's entry: the SEAL's six values, maxima and armours, the shot's damage inputs and the
//! hit's body part) is run through `damage::on_weapon_hit` and held bit for bit to its `[cb] h` (the return: health,
//! values, armours, alive, m_lastprojectile) and its `[cb] U` (UpdateHealth's location and kind); GetDamage to the
//! line's `dmg`. Every `[cb] I` (HandleImpact) on a bullet: the range cut by the material and the answer held
//! (`damage::impact_range`). Negative controls: no armour, the head weighted once, the limbs not capped by the
//! body's share, no FTS scale -- each must break a line the record has.

use sim::damage::{self, Health, Shot, Victim};

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_CB_REC")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/cb-shoot-3/run.log:{h}/.cache/socom-combat/cb-shoot-1/run.log:{h}/.cache/socom-combat/cb-die-1/run.log"))
        .split(':')
        .map(str::to_string)
        .collect()
}

fn f(s: &str) -> f32 {
    if s == "-" {
        return f32::NAN;
    }
    let neg = s.starts_with('-');
    let t = s.trim_start_matches('-');
    let v = parse_hex(t);
    if neg {
        -v
    } else {
        v
    }
}

fn parse_hex(t: &str) -> f32 {
    // %a of a double: 0x1.xxxp+e or 0x0p+0
    let t = t.trim_start_matches("0x");
    let (m, e) = t.split_once('p').unwrap();
    let e: i32 = e.parse().unwrap();
    let (i, frac) = m.split_once('.').unwrap_or((m, ""));
    let mut v = i.parse::<u64>().unwrap() as f64;
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16).unwrap() as f64 * scale;
        scale /= 16.0;
    }
    (v * 2f64.powi(e)) as f32
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag}"));
    &t[i + 1..]
}

fn six(t: &[&str], tag: &str) -> [f32; 6] {
    let a = after(t, tag);
    std::array::from_fn(|i| f(a[i]))
}

#[derive(Debug)]
struct Case {
    line: String,
    v: Victim,
    s: Shot,
    part: Option<Vec<u8>>,
    dmg: f32,
    lpj: bool,
    after: Option<(f32, [f32; 6], [f32; 6], bool, bool)>,
    upd: Vec<(usize, u8, f32, f32, bool, bool)>,
}

fn cases(log: &str) -> (Vec<Case>, Vec<String>) {
    let r = gamez::runlog::open(log).expect("the record");
    let mut out: Vec<Case> = vec![];
    let mut imps = vec![];
    use std::io::BufRead;
    for l in r.split(b'\n') {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        if !l.starts_with("[cb] ") {
            continue;
        }
        let t: Vec<&str> = l.split_whitespace().collect();
        match t[1] {
            "I" => imps.push(l.clone()),
            "H" => {
                if after(&t, "imp")[0] == "-" {
                    continue;
                }
                let w = after(&t, "w");
                let ip = after(&t, "ip");
                let pos = after(&t, "pos");
                let part = after(&t, "part");
                let s = Shot {
                    shooter: after(&t, "sh")[0].parse::<i64>().unwrap() as u32,
                    item: w[0].parse::<i32>().unwrap() as u8,
                    id_type: w[1].parse::<i32>().unwrap() as u8,
                    first_hit: after(&t, "fh")[0] == "1",
                    inst: [f(ip[0]), f(ip[1]), f(ip[2])],
                    impact: f(after(&t, "imp")[0]),
                    explosion: f(after(&t, "xd")[0]),
                    radius: f(after(&t, "xr")[0]),
                    pierce: f(after(&t, "ap")[0]),
                    bonus: f(after(&t, "bon")[0]),
                    effective: f(after(&t, "eff")[0]),
                    max_range: f(after(&t, "max")[0]),
                    detonated: after(&t, "det")[0] == "1",
                };
                let lpj = after(&t, "lpj")[0] == "1";
                let v = Victim {
                    id: t[2].parse().unwrap(),
                    pos: [f(pos[0]), f(pos[1]), f(pos[2])],
                    health: Health {
                        ffc: six(&t, "ffc"),
                        max: six(&t, "mx"),
                        armor: six(&t, "ar"),
                        health: f(after(&t, "hp")[0]),
                        alive: after(&t, "alive")[0] == "1",
                    },
                    active: after(&t, "act")[0] == "1",
                    last_projectile: if lpj { Some(1) } else { None },
                    last_shooter: 0,
                };
                let part = if part[0] == "-1" { None } else { Some(part[1].as_bytes().to_vec()) };
                out.push(Case {
                    line: l.clone(),
                    v,
                    s,
                    part,
                    dmg: f(after(&t, "dmg")[0]),
                    lpj,
                    after: None,
                    upd: vec![],
                });
            }
            "U" => {
                if let Some(c) = out.last_mut() {
                    if c.after.is_none() {
                        let hp = after(&t, "hp");
                        let al = after(&t, "alive");
                        c.upd.push((
                            t[3].parse().unwrap(),
                            t[4].parse().unwrap(),
                            f(hp[0]),
                            f(hp[1]),
                            al[0] == "1",
                            al[1] == "1",
                        ));
                    }
                }
            }
            "h" => {
                if let Some(c) = out.last_mut() {
                    if c.after.is_none() && c.v.id.to_string() == t[2] {
                        c.after = Some((
                            f(after(&t, "hp")[0]),
                            six(&t, "ffc"),
                            six(&t, "ar"),
                            after(&t, "alive")[0] == "1",
                            after(&t, "lpj")[0] == "1",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    (out, imps)
}

/// Each posed SEAL's character type (`[sim] PN type <name>` the player's, `[ai] <id> PN type <name>` another's).
fn pn_types(log: &str) -> std::collections::HashMap<u32, String> {
    use std::io::BufRead;
    let mut m = std::collections::HashMap::new();
    for l in gamez::runlog::open(log).expect("the record").split(b'\n') {
        let l = String::from_utf8_lossy(&l.unwrap()).into_owned();
        let t: Vec<&str> = l.split_whitespace().collect();
        if l.starts_with("[sim] PN type ") {
            m.entry(2).or_insert(t[3].to_string());
        } else if l.starts_with("[ai] ") && t.get(2) == Some(&"PN") && t.get(3) == Some(&"type") {
            m.entry(t[1].parse().unwrap()).or_insert(t[4].to_string());
        }
    }
    m
}

fn bits6(a: &[f32; 6]) -> [u32; 6] {
    a.map(|x| x.to_bits())
}

/// Runs every case; answers (held, differing, refused) and the first difference.
fn run(cs: &[Case]) -> (usize, usize, usize, Option<String>) {
    let (mut held, mut bad, mut refused) = (0, 0, 0);
    let mut first = None;
    for c in cs {
        let mut v = c.v;
        let r = damage::on_weapon_hit(&mut v, &c.s, c.part.as_deref(), 1);
        let o = match r {
            Ok(o) => o,
            Err(e) => {
                refused += 1;
                if first.is_none() {
                    first = Some(format!("refused: {e}: {}", c.line));
                }
                continue;
            }
        };
        let Some((hp, ffc, ar, alive, lpj)) = c.after else { continue };
        let mut ok = hp.to_bits() == v.health.health.to_bits()
            && bits6(&ffc) == bits6(&v.health.ffc)
            && bits6(&ar) == bits6(&v.health.armor)
            && alive == v.health.alive
            && lpj == (v.last_projectile == Some(1));
        if let Some(d) = o.damage {
            ok &= d.to_bits() == c.dmg.to_bits();
        }
        // UpdateHealth's call: HandleDamage's (the last U before the return), its location and kind
        if let (Some(u), Some(&(w, ty, ..))) = (o.update, c.upd.last()) {
            ok &= w == o.where_ && ty == 5;
            let _ = u;
        } else if o.update.is_some() != !c.upd.is_empty() {
            ok = false;
        }
        if ok {
            held += 1;
        } else {
            bad += 1;
            if first.is_none() {
                first = Some(format!(
                    "{}\n  got hp {:?} ffc {:?} ar {:?} alive {} out {:?}\n  want {:?} upd {:?}",
                    c.line, v.health.health, v.health.ffc, v.health.armor, v.health.alive, o, c.after, c.upd
                ));
            }
        }
    }
    let _ = cs.iter().filter(|c| c.lpj).count();
    (held, bad, refused, first)
}

#[test]
fn damage_record() {
    for log in recs() {
        if !gamez::runlog::exists(&log) {
            eprintln!("no record at {log}: skipped");
            continue;
        }
        eprintln!("{log}:");
        one(&log);
    }
}

fn one(log: &str) {
    let log = log.to_string();
    let (cs, imps) = cases(&log);
    assert!(!cs.is_empty(), "the record has no [cb] H line");
    let (held, bad, refused, first) = run(&cs);
    let player = cs.iter().filter(|c| c.s.shooter == 2).count();
    let kills = cs
        .iter()
        .filter(|c| c.v.health.alive && matches!(c.after, Some((_, _, _, false, _))))
        .count();
    eprintln!(
        "damage: {} hits ({} the player's, {} kills): {held} held, {bad} differ, {refused} refused",
        cs.len(),
        player,
        kills
    );
    if let Some(m) = &first {
        eprintln!("first: {m}");
    }
    assert_eq!(bad, 0);
    assert_eq!(refused, 0);

    // HandleImpact on a bullet (no grenade-launcher round, no arming distance): the range and answer
    let mut ih = 0;
    for l in &imps {
        let t: Vec<&str> = l.split_whitespace().collect();
        let pen = after(&t, "pen")[0];
        let ad = f(after(&t, "ad")[0]);
        let w = after(&t, "w");
        if pen == "-" || ad > 0.0 || matches!(w[1], "121" | "151") {
            continue;
        }
        let d = f(after(&t, "d")[0]);
        let rg = f(after(&t, "rg")[0]);
        let ap = f(after(&t, "ap")[0]);
        let ret: u8 = after(&t, "->")[0].parse().unwrap();
        let rg2 = f(after(&t, "->")[2]);
        let (r, cur) = damage::impact_range(rg, d, f(pen), ap);
        assert_eq!((r, cur.to_bits()), (ret, rg2.to_bits()), "{l}");
        ih += 1;
    }
    eprintln!("impacts: {} lines, {ih} bullets held", imps.len());

    // HEALTH_PARAMS (character.rdr, `gamez::chars::parse_health`): each SEAL's first hit while whole (values at their
    // maxima) against its type's (the PN line names it); a custom type (UiCharType*) named by the types it could be
    if let Some(disc) = oracle::disc() {
        let game = disc
            .entries()
            .iter()
            .map(|e| e.path.to_ascii_lowercase())
            .find(|p| p.ends_with("/m51.zdb"))
            .expect("m51.zdb");
        let mut files = gamez::files::Files::new(disc);
        files.mount(Some(&game)).expect("the package");
        let crdr = gamez::chars::read_rdr(&mut files, b"character.rdr").expect("character.rdr");
        let chars = gamez::chars::Characters::open(&crdr, &mut gamez::chars::BodyIds::default());
        let types = pn_types(&log);
        let mut seen = std::collections::HashSet::new();
        let (mut held, mut custom) = (0, 0);
        for c in &cs {
            if !seen.insert(c.v.id) || c.v.health.ffc != c.v.health.max {
                continue;
            }
            let t = types.get(&c.v.id).expect("the SEAL's PN line");
            let want = [c.v.health.ffc, c.v.health.armor, c.v.health.max];
            match chars.find(t.as_bytes()) {
                Some(i) => {
                    let mut h = chars.types[i].health;
                    // (the kit's vest, PostSetupItems: none of these SEALs carries item 201 / 202 -- their Wk lines)
                    h[1][3] = h[1][3].max(0.0);
                    assert_eq!(h, want, "SEAL {} type {t}: HEALTH_PARAMS", c.v.id);
                    held += 1;
                }
                None => {
                    let could: Vec<String> = chars
                        .types
                        .iter()
                        .filter(|x| x.health == want)
                        .map(|x| String::from_utf8_lossy(&x.name).into_owned())
                        .collect();
                    eprintln!("SEAL {} custom type {t}: HEALTH_PARAMS as {could:?}", c.v.id);
                    assert!(!could.is_empty(), "SEAL {}: no type carries its health", c.v.id);
                    custom += 1;
                }
            }
        }
        eprintln!("HEALTH_PARAMS: {held} SEALs held to their types, {custom} custom types matched");

        // the weapons' damage fields (damage::WeaponK: zweapon.rdr's ZWEAPON / ZAMMO, the world's scale) against each
        // hit's `imp ap xd xr eff max bon`
        let mut d2 = oracle::disc().unwrap();
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
        let scale = f32::from_le_bytes(ovl.ftscore.at(0x3DFE10, 4).expect("OVL1").try_into().unwrap());
        let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
        let wr = gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap();
        let mut ws = std::collections::BTreeSet::new();
        for c in &cs {
            let k = damage::WeaponK::read(&wr, c.s.item, scale).expect("the weapon's entry");
            let s = &c.s;
            let want = [s.impact, s.pierce, s.explosion, s.radius, s.effective, s.max_range, s.bonus].map(f32::to_bits);
            let got = [k.impact, k.pierce, k.explosion, k.radius, k.effective, k.max_range, k.bonus].map(f32::to_bits);
            assert_eq!(got, want, "item {}: the weapon's damage fields {k:?}", s.item);
            ws.insert(s.item);
        }
        eprintln!("the weapons' damage fields held for items {ws:?}");
    }

    // the negative controls: each must break a line
    for k in 1..=4u8 {
        damage::set_control(k);
        let (_, bad, _, _) = run(&cs);
        damage::set_control(0);
        eprintln!("control {k}: {bad} differ");
        assert!(bad > 0, "control {k} broke nothing");
    }
}
