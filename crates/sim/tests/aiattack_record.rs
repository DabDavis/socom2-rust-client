//! Lane ai17: the AI's trigger and its kit's fire -- AttackTick's FireWhenReady (`sim::aifire::fire_when_ready`), the
//! trigger it sets (`Kit::set_trigger`, CSealCtrl::SetTrigger) and the AI kit's tick (`Kit::will_fire_gate`,
//! CZKit::WillFireWeapon, with the cadence HandleFireWeapon leaves: the burst counted, `m_81c` the fire delay run down)
//! held to the port's records ai17-die-1 (`SIM=2 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 PLAT_AI_TRACE=1 PLAT_CB_TRACE=1
//! PLAT_CB_PLAYER_WEAK=1 tools/sim_record.sh OUT test/sim_combat_die.pad`, socom-port branch ai 117824f) and ai17-shoot-1
//! (sim_combat_shoot.pad, not WEAK); SOCOM_AIATTACK_RECS overrides, colon-separated.
//!
//! Lines: `[ai] <id> Fr` (FireWhenReady's inputs -- the node's facing along the look, CanFire, CheckLineOfFire, the
//! aim's dot and the weapon's state -- and its answer), `[ai] <id> At` / `Fp` (AttackTick, the trigger after it) and
//! `[cb] Ak` (every other SEAL's CZKit::Tick: the trigger, the raise's Weight, CanFire, the kit before and after) with
//! the `[cb] Af` rounds inside it (printed before it). SetAimPointW's answer (func_0060FA90) is not traced: where the
//! answer depends on it, it is taken from the record and counted (`aim_fed`). The facing test (flag 0x2000000) is
//! never decisive in these records (no AI shot with the flag), nor are CheckLineOfFire (never false) and CanFire (taken true, nothing changes).
//!
//! Negative controls (AIATTACK_NEG): 1 the stack's signals' let-go dropped, 2 the trigger set without its edge state (down =
//! 1 at once), 3 the kit's fire delay ignored (m_81c taken as 0), 4 func_00572240's amount always the default.
//!
//! And every `[ai] <id> Uf` (func_00572240, m_underfire's writer: HandleEvent's weapon-fire and WEPHIT arms) through
//! `sim::shotat::take`: m_underfire after, the shooter.
mod common;

use sim::aifire::{self, FireParams, ReadyIn};
use std::collections::HashMap;
use std::io::BufRead;

fn recs() -> String {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_AIATTACK_RECS")
        .unwrap_or_else(|_| format!("{h}/.cache/socom-combat/ai17-die-1:{h}/.cache/socom-combat/ai17-shoot-1"))
}

fn hexf(s: &str) -> f32 {
    sim::record::hexf(s).unwrap_or_else(|| panic!("hex float {s}"))
}

fn after<'a>(t: &'a [&'a str], tag: &str) -> &'a [&'a str] {
    let i = t.iter().position(|w| *w == tag).unwrap_or_else(|| panic!("no {tag} in {t:?}"));
    &t[i + 1..]
}

#[derive(Default, Debug)]
struct Count {
    fr: usize,
    fr_same: usize,
    aim_fed: usize,
    trig: usize,
    trig_same: usize,
    ak: usize,
    ak_fire_same: usize,
    ak_fired: usize,
    ak_kit_same: usize,
    lof_false: usize,
    uf: usize,
    chose: usize,
    uf_same: usize,
    first_bad: Vec<String>,
}

impl Count {
    fn bad(&mut self, s: String) {
        if self.first_bad.len() < 12 {
            self.first_bad.push(s);
        }
    }
}

fn kit_weapons(disc: iso::Iso) -> Vec<sim::kit::KitWeapon> {
    let mut files = gamez::files::Files::new(disc);
    let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").expect("ZWEAPON.ZAR"), 0, 1).expect("ZWEAPON.ZAR");
    let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").expect("zweapon.rdr")).unwrap()).unwrap());
    wl.list
        .iter()
        .map(|w| sim::kit::KitWeapon {
            id: w.id,
            id_type: ui::equip::id_type(w.id),
            reload_time: w.reload_time,
            reload_delay: w.reload_delay,
            reload_delay_after_shot: w.reload_delay_after_shot,
            fire_wait: w.fire_wait,
            reload_after_shot: w.reload_after_shot,
            projectiles: w.default_ammo.as_ref().and_then(|n| wl.ammo.iter().position(|(a, _)| a == n)).map_or(1, |i| wl.ammo_projectiles[i]),
            max_fire_mode: w.max_fire_mode,
            has_fire_modes: w.has_fire_modes,
            known: true,
            recoil_pct: w.recoil_pct,
            max_range: 0.0,
            ai_range: w.ai_range,
            sound_radius: 0.0,
            zoom_modes: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.0).unwrap_or_default(),
            num_zoom: sim::kit::KitWeapon::zoom_from(&w.zoom_modes).map(|z| z.1).unwrap_or(0),
        })
        .collect()
}

fn run(log: &str, ws: &[sim::kit::KitWeapon], uk: &sim::shotat::UnderK, neg: u32) -> Count {
    let mut c = Count::default();
    let r = gamez::runlog::open(log).expect("the record");
    // per SEAL: the last Fr answer this tick (taken by the next At), the trigger the last Fp left, Af rounds seen
    let mut fr_ans: HashMap<u32, bool> = HashMap::new();
    let mut trig: HashMap<u32, i32> = HashMap::new();
    let mut af: HashMap<u32, usize> = HashMap::new();
    let mut am_empty: HashMap<u32, bool> = HashMap::new();
    let of = |id: u8| ws.iter().find(|w| w.id == id).copied();
    for (ln, line) in r.split(b'\n').enumerate() {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix("[cb] Af ") {
            let id: u32 = rest.split(' ').next().unwrap().parse().unwrap_or(u32::MAX);
            *af.entry(id).or_default() += 1;
            continue;
        }
        if let Some(rest) = line.strip_prefix("[cb] Ak ") {
            let t: Vec<&str> = rest.split(' ').collect();
            let id: u32 = t[0].parse().unwrap();
            let tr: i32 = after(&t, "tr")[0].parse().unwrap();
            let ww = hexf(after(&t, "ww")[0]);
            let cf = after(&t, "cf")[0] == "1";
            let dt = hexf(after(&t, "dt")[0]);
            let kb = sim::record::kit_line(&after(&t, "dt")[1..]).expect("the kit before");
            let ka = sim::record::kit_line(after(&t, "->")).expect("the kit after");
            let rounds = af.remove(&id).unwrap_or(0);
            c.ak += 1;
            // the trigger the kit read: the latest seen of it (AttackTick's comes before the kit's tick)
            trig.insert(id, tr);
            let mut k = sim::kit::Kit::from_line(&kb, &of, [0; 4]);
            k.on = true;
            k.trigger = tr;
            if neg == 3 {
                k.m_81c = 0.0;
            }
            // CZKit::Tick: a fire delay running returns before the trigger is answered
            let fired = if kb.fire_delay != 0.0 {
                false
            } else {
                match k.will_fire_gate(ww, false, &mut |_| Ok(cf)) {
                    Ok(f) => f,
                    Err(e) => {
                        c.bad(format!("line {ln}: SEAL {id}: refused {e}"));
                        continue;
                    }
                }
            };
            if fired == (rounds > 0) {
                c.ak_fire_same += 1;
            } else {
                c.bad(format!("line {ln}: SEAL {id}: fire ours {fired} the record's rounds {rounds} (tr {tr} ww {ww} cf {cf} bc {} 81c {})", kb.burst_count, kb.m_81c));
            }
            if rounds > 0 {
                c.ak_fired += 1;
            }
            // the cadence: on a pull the burst counted and m_81c the fire delay, then m_81c run down by dT
            // (stopped at 0); the delay's own path leaves both
            if kb.fire_delay == 0.0 {
                // (no pull: an empty magazine's click counts the burst, or asks the reload -- refused here)
                let reload = !fired && k.empty_click(false);
                if reload {
                    c.bad(format!("line {ln}: SEAL {id}: the empty magazine's reload (kit_reload: the body's)"));
                }
                let (bc, mut m81) = if fired { (k.burst_count + 1, k.get_fire_delay()) } else { (k.burst_count, k.m_81c) };
                m81 -= dt;
                if m81 <= 0.0 {
                    m81 = 0.0;
                }
                if bc == ka.burst_count && m81.to_bits() == ka.m_81c.to_bits() {
                    c.ak_kit_same += 1;
                } else {
                    c.bad(format!("line {ln}: SEAL {id}: bc/81c ours {bc} {m81:e} the record's {} {:e}", ka.burst_count, ka.m_81c));
                }
            } else {
                c.ak_kit_same += 1;
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("[ai] ") else { continue };
        let t: Vec<&str> = rest.split(' ').collect();
        if t.len() < 2 {
            continue;
        }
        let Ok(id) = t[0].parse::<u32>() else { continue };
        match t[1] {
            "Fr" => {
                c.fr += 1;
                let dt = hexf(t[2]);
                let mut p = FireParams {
                    flags: u32::from_str_radix(after(&t, "fl")[0], 16).unwrap(),
                    timeout: hexf(after(&t, "to")[0]),
                    delay: hexf(after(&t, "dl")[0]),
                    ..Default::default()
                };
                let out = after(&t, "->");
                let ans = out[0] == "1";
                let fl_out = u32::from_str_radix(after(out, "fl")[0], 16).unwrap();
                let to_out = hexf(after(out, "to")[0]);
                let dl_out = hexf(after(out, "dl")[0]);
                let mut i = ReadyIn {
                    facing_dot: hexf(after(&t, "fz")[0]),
                    can_fire: after(&t, "cf")[0] == "1",
                    line_of_fire: after(&t, "lf")[0] == "1",
                    aim_set: true,
                    aim_dot: hexf(after(out, "ad")[0]),
                    weapon_state: after(out, "ws")[0].parse().unwrap(),
                };
                if !i.line_of_fire && p.flags & 0x800000 != 0 {
                    c.lof_false += 1;
                }
                let go = |i: &ReadyIn| {
                    let mut q = p;
                    let a = aifire::fire_when_ready(&mut q, i, dt);
                    (a, q)
                };
                let (a1, q1) = go(&i);
                i.aim_set = false;
                let (a0, q0) = go(&i);
                let (a, q) = if a1 == a0 && q1 == q0 {
                    (a1, q1)
                } else {
                    c.aim_fed += 1;
                    if a1 == ans { (a1, q1) } else { (a0, q0) }
                };
                p = q;
                if a == ans && p.flags == fl_out && p.timeout.to_bits() == to_out.to_bits() && p.delay.to_bits() == dl_out.to_bits() {
                    c.fr_same += 1;
                } else {
                    c.bad(format!("line {ln}: SEAL {id} Fr: ours {a} {:x} {:e} {:e} the record's {ans} {fl_out:x} {to_out:e} {dl_out:e}", p.flags, p.timeout, p.delay));
                }
                fr_ans.insert(id, ans);
            }
            "Fp" => {
                let tr_after: i32 = after(&t, "tr")[0].parse().unwrap();
                if let (Some(ans), Some(&before)) = (fr_ans.remove(&id), trig.get(&id)) {
                    c.trig += 1;
                    let mut k = sim::kit::Kit { trigger: before, ..Default::default() };
                    if am_empty.get(&id) == Some(&true) {
                        c.chose += 1;
                        k.set_trigger(false);
                    }
                    if neg == 2 {
                        k.trigger = i32::from(ans);
                    } else {
                        k.set_trigger(ans);
                    }
                    if k.trigger == tr_after {
                        c.trig_same += 1;
                    } else {
                        c.bad(format!("line {ln}: SEAL {id}: trigger {before} -> ours {} the record's {tr_after} (answer {ans})", k.trigger));
                    }
                }
                trig.insert(id, tr_after);
            }
            "Uf" => {
                // func_00572240 (`shotat::take`): the amount (0: the default) added to m_underfire, the shooter's spot and id
                c.uf += 1;
                let sh: i32 = t[2].parse().unwrap();
                let amount = hexf(t[3]);
                let before = hexf(after(&t, "uf")[0]);
                let out = after(&t, "->");
                let sp = after(&t, "sp");
                let sp = [hexf(sp[0]), hexf(sp[1]), hexf(sp[2])];
                let mut u = sim::shotat::UnderFire {
                    underfire: sim::aware::Decay { value: before, goal: 0.0, exponential: false },
                    pos: [0.0; 3],
                    shooter: None,
                    courage: 0.0,
                };
                let alert = (sh >= 0).then_some((sh as u32, sp));
                sim::shotat::take(&mut u, uk, alert, if neg == 4 { uk.amount } else { amount });
                if u.underfire.value.to_bits() == hexf(out[0]).to_bits() && (sh < 0 || u.shooter == Some(after(&t, "sh")[0].parse().unwrap())) {
                    c.uf_same += 1;
                } else {
                    c.bad(format!("line {ln}: SEAL {id} Uf: ours {:e} the record's {}", u.underfire.value, out[0]));
                }
            }
            "P" => {
                // a state signalled on the controller's own stack (CAiState::Signal, OVL2 0x5F6FA0): the trigger let go
                // twice -- UP whatever it was (`aitask`'s StackSignal)
                if neg != 1
                    && after(&t, "r")[0] == "1"
                    && let Some(tr) = trig.get_mut(&id)
                {
                    let mut k = sim::kit::Kit { trigger: *tr, ..Default::default() };
                    k.set_trigger(false);
                    k.set_trigger(false);
                    *tr = k.trigger;
                }
            }
            "At" => {
                // CurItemHasAmmo at the tick's entry: empty, and the tick went on to the aim, ChooseWeapon ran and
                // (a weapon found) let the trigger go once (seal_ai.cpp's SetTrigger(false) after the pick)
                let am = t.iter().position(|w| *w == "am").map(|i| t[i + 1] == "1");
                am_empty.insert(id, am == Some(false));
            }
            _ => {}
        }
    }
    c
}

#[test]
fn aiattack_record() {
    let recs = recs();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("aiattack_record", &recs);
    let ws = kit_weapons(disc);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let uk = sim::shotat::UnderK::new(&ovl.zsealetc).expect("func_00572240's data");
    let neg: u32 = std::env::var("AIATTACK_NEG").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut broke = false;
    for d in recs.split(':') {
        let log = format!("{d}/run.log");
        if !gamez::runlog::exists(&log) {
            println!("SKIP: {log}");
            continue;
        }
        let c = run(&log, &ws, &uk, neg);
        println!(
            "{d}: m_underfire taken {}/{}; Fr {}/{} (SetAimPointW's answer fed {}, line of fire refused {}), trigger {}/{} (ChooseWeapon's let-go {}), kit ticks {}: the pull {}/{} ({} fired), the burst and m_81c {}/{}",
            c.uf_same, c.uf, c.fr_same, c.fr, c.aim_fed, c.lof_false, c.trig_same, c.trig, c.chose, c.ak, c.ak_fire_same, c.ak, c.ak_fired, c.ak_kit_same, c.ak
        );
        for b in &c.first_bad {
            println!("  {b}");
        }
        if neg == 0 {
            assert!(c.fr > 0 && c.ak > 0, "{d}: no Fr or Ak lines (made before socom-port 117824f?)");
            assert_eq!(c.fr_same, c.fr, "{d}: FireWhenReady");
            assert_eq!(c.trig_same, c.trig, "{d}: the trigger");
            assert_eq!(c.uf_same, c.uf, "{d}: func_00572240");
            assert_eq!(c.ak_fire_same, c.ak, "{d}: the kit's pull");
            assert_eq!(c.ak_kit_same, c.ak, "{d}: the burst and the fire delay");
        } else {
            broke |= c.fr_same < c.fr || c.trig_same < c.trig || c.ak_fire_same < c.ak || c.ak_kit_same < c.ak || c.uf_same < c.uf;
        }
    }
    assert!(neg == 0 || broke, "negative control {neg} broke nothing");
}

/// Lane ai19: CAiWepHint::GetWeaponAccuracy (`KitWeapon::ai_accuracy`, AttackTick's ChooseWeapon test and
/// func_0055F0A0's spread) and the reader's `ai_params` (`ui::equip::Weapon::ai_range`) held to the records: each
/// `[ai] <id> Fw` line's `wa` (the accuracy at its `di`) against ours over the weapon whose optimal range the SEAL's
/// last `Aw` line printed (`er`: m_ai_params' two ends) -- that range found in the disc's list (the reader), its
/// `hard_min` the list's (refused where weapons of that range disagree). Control AIACC_NEG=1: the accuracy doubled -- NOT decisive here
/// (every recorded shot is within the default range 50..1000: the answer 1 either way).
#[test]
fn ai_weapon_accuracy() {
    let recs = recs();
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("ai_weapon_accuracy", &recs);
    {
        let mut files = gamez::files::Files::new(oracle::disc().unwrap());
        let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").unwrap(), 0, 1).unwrap();
        let b = wz.fetch(wz.root.find(b"zweapon.rdr").unwrap()).unwrap();
        let has = |p: &[u8]| b.windows(p.len()).filter(|w| w.eq_ignore_ascii_case(p)).count();
        println!("zweapon.rdr: `ai_params` {} times, `optimal_range` {}, `hard_min` {}", has(b"ai_params"), has(b"optimal_range"), has(b"hard_min"));
    }
    let ws = kit_weapons(disc);
    let neg = std::env::var("AIACC_NEG").is_ok();
    let mut broke = false;
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for w in &ws {
        *kinds.entry(format!("{:?}", w.ai_range)).or_default() += 1;
    }
    println!("the disc's weapons by m_ai_params: {kinds:?}");
    for d in recs.split(':') {
        let log = format!("{d}/run.log");
        if !gamez::runlog::exists(&log) {
            continue;
        }
        let r = gamez::runlog::open(&log).unwrap();
        let mut er: std::collections::HashMap<String, (f32, f32)> = Default::default();
        let (mut n, mut same, mut unknown, mut ambiguous) = (0, 0, 0, 0);
        let mut first: Option<String> = None;
        let mut seen: std::collections::BTreeMap<String, usize> = Default::default();
        for l in r.split(b'\n') {
            let l = l.unwrap();
            if !l.starts_with(b"[ai] ") {
                continue;
            }
            let s = String::from_utf8_lossy(&l).into_owned();
            let t: Vec<&str> = s.split_whitespace().collect();
            match t.get(2) {
                Some(&"Aw") => {
                    let e = after(&t, "er");
                    er.insert(t[1].to_string(), (hexf(e[0]), hexf(e[1])));
                }
                Some(&"Fw") => {
                    let (i, o) = t.split_at(t.iter().position(|w| *w == "->").unwrap());
                    if after(i, "s4")[0] == "1" || u32::from_str_radix(after(i, "fl")[0], 16).unwrap() & 0x40C0000 != 0 {
                        continue;
                    }
                    let Some(&(lo, hi)) = er.get(t[1]) else { continue };
                    let wa = hexf(after(o, "wa")[0]);
                    if wa < 0.0 {
                        continue; // no weapon
                    }
                    n += 1;
                    *seen.entry(format!("{lo}..{hi} {}", if wa == 1.0 { "1" } else if wa == 0.0 { "0" } else { "between" })).or_default() += 1;
                    let of: Vec<&sim::kit::KitWeapon> = ws.iter().filter(|w| w.ai_range.0 == lo && w.ai_range.1 == hi).collect();
                    if of.is_empty() {
                        unknown += 1;
                        continue;
                    }
                    if of.iter().any(|w| w.ai_range.2 != of[0].ai_range.2) {
                        ambiguous += 1;
                        continue;
                    }
                    let ours = of[0].ai_accuracy(hexf(after(o, "di")[0]), neg);
                    if ours.to_bits() == wa.to_bits() {
                        same += 1;
                    } else if first.is_none() {
                        first = Some(format!("SEAL {}: range {lo}..{hi} at {}: ours {ours} the record's {wa}", t[1], hexf(after(o, "di")[0])));
                    }
                }
                _ => {}
            }
        }
        println!("{d}: GetWeaponAccuracy {same}/{n} (range not in the list {unknown}, hard_min ambiguous {ambiguous}) first {first:?}; by range and answer {seen:?}");
        if neg {
            broke |= same < n;
        } else {
            assert!(n > 0, "{d}: no Fw lines with an Aw range");
            assert_eq!(unknown + ambiguous, 0, "{d}: the reader's ranges");
            assert_eq!(same, n, "{d}: GetWeaponAccuracy");
        }
    }
    // (not decisive in these records: every shot at 50..1000, inside it -- the control is said, not asserted)
    println!("control {}: {}", neg, if broke { "parts" } else { "agrees everywhere (not decisive)" });
}
