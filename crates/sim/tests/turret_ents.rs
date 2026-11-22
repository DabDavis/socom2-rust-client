//! Lane sense4: the turrets as the target lists read them ([`sim::hookups::turret_ents`]: LoadTurrets' hookups over
//! the landmarks and the world, m_posW the translation of BuildMTW(yaw joint's parent) -- SampleDynamics/UpdatePosW --,
//! m_max_target_range_sq the definition's visual_range squared, the team | 1 << 27) held to the records' first `[sn] E`
//! lines of the type-3 entities (in m_list order: the turrets are made before any SEAL). Records: SOCOM_TLIST_RECS
//! (default sn3-meet6A, sn-meetC).
mod common;

#[test]
fn turret_ents() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_TLIST_RECS")
        .unwrap_or_else(|_| ["sn3-meet6A", "sn-meetC"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":"));
    common::require_records("turret_ents", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let t = gamez::chars::read_rdr(&mut files, b"ai_turrets.rdr").expect("ai_turrets.rdr");
    let defs = sim::hookups::defs(&t, b"TURRET");
    let ours = sim::hookups::turret_ents(&world.landmarks, &world.tree, &defs);
    println!("ours: {ours:?}");
    let mut checked = 0;
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let mut rec: Vec<(u32, [f32; 3], f32)> = vec![];
        let mut seen = std::collections::HashSet::new();
        let log = String::from_utf8_lossy(&log);
        for l in log.lines() {
            let Some(r) = l.strip_prefix("[sn] E ") else { continue };
            let t: Vec<&str> = r.split(' ').collect();
            if t.get(1) != Some(&"3") || !seen.insert(t[0].to_string()) {
                continue;
            }
            let h = |i: usize| sim::record::hexf(t[i]).unwrap();
            rec.push((u32::from_str_radix(t[5], 16).unwrap(), [h(6), h(7), h(8)], h(9)));
            if seen.len() == 2 {
                break;
            }
        }
        println!("{dir}: record {rec:?}");
        assert_eq!(rec.len(), ours.len(), "{dir}: the turrets' count");
        for (o, r) in ours.iter().zip(&rec) {
            assert_eq!(o.team, r.0, "{dir}: {}'s team", String::from_utf8_lossy(&o.name));
            assert_eq!(o.pos.map(|p| p.map(f32::to_bits)), Some(r.1.map(f32::to_bits)), "{dir}: {}'s m_posW", String::from_utf8_lossy(&o.name));
            assert_eq!(o.max_range_sq.to_bits(), r.2.to_bits(), "{dir}: {}'s range", String::from_utf8_lossy(&o.name));
            checked += 1;
        }
    }
    println!("turret_ents: {checked} turrets held");
}
