//! Lane combat2: a direct-fire round's one frame (`sim::round`) held to the port's records cb-shoot-3 and cb-shoot-1
//! (lane combat's: `PLAT_DI_TRACE=1 PLAT_CB_TRACE=1`, SOCOM_CB_REC overrides). Every direct-fire ray the record
//! registered (`[di] B 50002 40 <owner>`: the direct-fire set, the owner ignored) is walked from its listed hits
//! (HandleIntersections + HandleImpact, `Round::walk`) and the walk's impacts held bit for bit to the record's
//! `[cb] I` lines for it, in order: the hit, the distance squared, the range before and after, the answer, the SEAL
//! remembered (`m_78`) and the echo; a ray with nothing in range must have none. The ray's length is 1.1 of the
//! weapon's Maximum_Range (by the world's scale): PreTick's ONE_FRAME arm. A person hit's SEAL is the nearest
//! SEAL's place on the frame's `[sim] S` lines (not the I line's). Negative controls (sim::round::set_control):
//! 1 no penetration cut, 2 the SEAL hit not remembered (m_78), 3 the ray only the range long -- each must break.
mod common;
use sim::collide::{self, Hit};
use sim::round::{self, RHit, Round};

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_CB_REC")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/cb-shoot-3:{h}/.cache/socom-combat/cb-shoot-1"))
        .split(':')
        .map(str::to_string)
        .collect()
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag}"));
    &t[i + 1..]
}

struct ILine {
    shooter: i64,
    weapon: u8,
    hit: [u32; 3],
    seal: i64,
    d: u32,
    rg: u32,
    r: u8,
    rg2: u32,
    m78: i64,
    echo: bool,
}

fn parse_i(l: &str) -> ILine {
    let t: Vec<&str> = l.split_whitespace().collect();
    let h = after(&t, "hit");
    let a = after(&t, "->");
    ILine {
        shooter: t[2].parse().unwrap(),
        weapon: after(&t, "w")[0].parse::<i32>().unwrap() as u8,
        hit: [hexf(h[0]).to_bits(), hexf(h[1]).to_bits(), hexf(h[2]).to_bits()],
        seal: after(&t, "seal")[0].parse().unwrap(),
        d: hexf(after(&t, "d")[0]).to_bits(),
        rg: hexf(after(&t, "rg")[0]).to_bits(),
        r: a[0].parse().unwrap(),
        rg2: hexf(a[2]).to_bits(),
        m78: a[4].parse().unwrap(),
        echo: a[6] == "1",
    }
}

struct Ray {
    line: String,
    owner: Vec<u8>,
    tail: [f32; 3],
    tip: [f32; 3],
    hits: Vec<Hit>,
    seals: Vec<Option<u32>>,
    got: Vec<ILine>,
}

struct Env {
    mats: sim::material::Materials,
    person: usize,
    weapons: std::collections::HashMap<u8, sim::damage::WeaponK>,
}

fn run(log: &str, env: &Env, owners: &mut std::collections::HashMap<Vec<u8>, u8>) -> (usize, usize, usize, Vec<String>) {
    let r = gamez::runlog::open(log).expect("the record");
    use std::io::BufRead;
    let mut seals: std::collections::HashMap<u32, [f32; 3]> = Default::default();
    let mut rays: Vec<Ray> = vec![];
    let mut open: Vec<usize> = vec![];
    let mut orphans = 0;
    for l in r.split(b'\n') {
        let l = l.unwrap();
        if l.starts_with(b"[sim] S ") {
            let l = String::from_utf8_lossy(&l);
            let t: Vec<&str> = l.split(' ').collect();
            if let Some(i) = t.iter().position(|w| *w == "pos") {
                seals.insert(t[2].parse().unwrap(), [hexf(t[i + 1]), hexf(t[i + 2]), hexf(t[i + 3])]);
            }
        } else if l.starts_with(b"[di] B 50002 40 ") {
            let l = String::from_utf8_lossy(&l).into_owned();
            let d = collide::parse_di(&l, false).expect("a di line");
            // (each person hit's SEAL: the nearest place on the S lines, within 40 units across)
            let s = d
                .hits
                .iter()
                .map(|h| {
                    seals
                        .iter()
                        .map(|(id, p)| (*id, (p[0] - h.pos[0]).hypot(p[2] - h.pos[2])))
                        .filter(|x| x.1 < 40.0)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|x| x.0)
                })
                .collect();
            open.push(rays.len());
            rays.push(Ray {
                owner: d.set.ignore.clone().unwrap_or_default(),
                tail: d.set.tail,
                tip: d.set.tip,
                hits: d.hits,
                seals: s,
                got: vec![],
                line: l,
            });
        } else if l.starts_with(b"[cb] I ") {
            let i = parse_i(&String::from_utf8_lossy(&l));
            // the open ray that lists this hit (the latest first)
            let k = open
                .iter()
                .rev()
                .copied()
                .find(|&k| rays[k].hits.iter().any(|h| h.pos.map(f32::to_bits) == i.hit));
            match k {
                Some(k) => {
                    owners.insert(rays[k].owner.clone(), i.weapon);
                    rays[k].got.push(i);
                }
                None => orphans += 1,
            }
        } else if l.starts_with(b"[sim] F ") {
            open.clear();
        }
    }
    let (mut ok, mut impacts, mut lens) = (0, 0, 0);
    let mut bad = vec![];
    for ray in &rays {
        let w = *owners.get(&ray.owner).unwrap_or(&37);
        let k = &env.weapons[&w];
        // the ray's length: 1.1 of the range (PreTick's ONE_FRAME arm), as the controls take it
        let rk = round::RoundK {
            muzzle: 1.0,
            max_range: k.max_range,
            pierce: k.pierce,
            arming_distance: 0.0,
            explosion_radius: 0.0,
            launcher: false,
        };
        let d = [ray.tip[0] - ray.tail[0], ray.tip[1] - ray.tail[1], ray.tip[2] - ray.tail[2]];
        let mut rd = Round::launch(&rk, ray.tail, d, [0.0; 3]).unwrap();
        let e = (0..3).map(|i| (rd.tip[i] - ray.tip[i]).abs()).fold(0.0f32, f32::max);
        if e < 0.05 {
            lens += 1;
        }
        let hits: Vec<RHit> = ray
            .hits
            .iter()
            .zip(&ray.seals)
            .map(|(h, s)| {
                let material = if h.index == usize::MAX { 0 } else { env.mats.of_poly(h.material()) };
                RHit {
                    pos: h.pos,
                    norm: h.norm,
                    material,
                    seal: *s,
                    owned: false,
                }
            })
            .collect();
        let want = rd.walk(&hits, &env.mats, env.person, k.pierce);
        impacts += ray.got.len();
        let same = want.len() == ray.got.len()
            && want.iter().zip(&ray.got).all(|(a, b)| {
                hits[a.hit].pos.map(f32::to_bits) == b.hit
                    && a.dist.to_bits() == b.d
                    && a.range_before.to_bits() == b.rg
                    && a.result == b.r
                    && a.range.to_bits() == b.rg2
                    && a.m78.map_or(-1, |x| x as i64) == b.m78
                    && a.echo == b.echo
                    && (hits[a.hit].material != env.person || hits[a.hit].seal.map_or(-1, |x| x as i64) == b.seal)
            });
        if same {
            ok += 1;
        } else if bad.len() < 4 {
            bad.push(format!(
                "{}\n   want {:?}\n   got {:?}",
                &ray.line[..ray.line.len().min(160)],
                want.iter().map(|a| (a.hit, a.result, a.m78)).collect::<Vec<_>>(),
                ray.got.iter().map(|b| (b.shooter, b.r, b.m78)).collect::<Vec<_>>()
            ));
        }
    }
    assert_eq!(orphans, 0, "{log}: [cb] I lines no open ray listed");
    println!(
        "  {log}: {} rays: {ok} walked as the record ({impacts} impacts), {lens} of 1.1 x the range",
        rays.len()
    );
    (rays.len(), ok, lens, bad)
}

#[test]
fn round_record() {
    let recs: Vec<String> = recs()
        .into_iter()
        .filter(|d| gamez::runlog::exists(format!("{d}/run.log")))
        .collect();
    common::require_records("round_record", &recs.join(":"));
    if recs.is_empty() {
        return;
    }
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let scale = f32::from_le_bytes(ovl.ftscore.at(0x3DFE10, 4).unwrap().try_into().unwrap());
    let pname: Vec<u8> = ovl
        .ftscore
        .at(0x3FD328, 32)
        .unwrap()
        .iter()
        .take_while(|&&b| b != 0)
        .copied()
        .collect();
    let person = mats.resolve(&pname);
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wr = gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").unwrap()).unwrap()).unwrap();
    let weapons = [37u8, 62]
        .iter()
        .map(|&i| (i, sim::damage::WeaponK::read(&wr, i, scale).expect("the weapon")))
        .collect();
    let env = Env { mats, person, weapons };
    let mut total = (0, 0, 0);
    for d in &recs {
        let log = format!("{d}/run.log");
        let mut owners = Default::default();
        let (n, ok, lens, bad) = run(&log, &env, &mut owners);
        for b in &bad {
            println!("  DIFF {b}");
        }
        total = (total.0 + n, total.1 + ok, total.2 + lens);
    }
    assert!(total.0 > 0);
    assert_eq!(total.1, total.0, "every ray's impacts as the record's");
    assert_eq!(total.2, total.0, "every ray 1.1 x the range long");
    for c in 1..=3u8 {
        round::set_control(c);
        let mut t = (0, 0, 0);
        for d in &recs {
            let mut owners = Default::default();
            let (n, ok, lens, _) = run(&format!("{d}/run.log"), &env, &mut owners);
            t = (t.0 + n, t.1 + ok, t.2 + lens);
        }
        round::set_control(0);
        println!("  control {c}: {} of {} rays as the record, {} long right", t.1, t.0, t.2);
        assert!(t.1 < t.0 || t.2 < t.0, "control {c} must break a ray");
    }
}
