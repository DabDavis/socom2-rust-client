//! Lane pplayer10: the ladders and mounts the camera's tether asks after
//! (GetThirdPersonCamPos: `func_0054F6E0(player, true, true, true) || player->CanClimbLadder()`), counted
//! over the disc. CanClimbLadder is `CanTraverse(2)` (seal_env.cpp): the body's stored wall hit
//! (`m_1090`) on a polygon whose application flags' low three bits are 2 (`m_appflags & 7`,
//! `collide::Hit::appflags`) -- with no such polygon in a mission's collision the answer is false
//! whatever the player does. The census walks every collision polygon a mission loads: the world's
//! tree, its landmarks and every model of its asset libraries (props are instances of those).
//! SOCOM_LADDER_MAPS: a colon list of missions (default every map). M51 (the --play mission) HAS one
//! (`ladderupdown`'s two polygons, ~(5589, -210..-141, 3385): far from the start), so the ladder half is
//! not false by the map: `play::Player::mounted_or_ladder` answers false only while no probe of the
//! player's has met a ladder's polygon, and refuses after (asserted here: the polygons are found).

fn count(n: &gamez::node::Node, kinds: &mut [usize; 8]) {
    n.walk(&mut |x| {
        for d in &x.dis {
            let flags = u32::from_le_bytes(d.head[8..12].try_into().unwrap());
            kinds[((flags >> 20) & 7) as usize] += 1;
            if (flags >> 20) & 7 == 2 {
                println!("  ladder: {} {:08x} {:?}", String::from_utf8_lossy(&x.name), flags, d.points);
            }
        }
    });
}

#[test]
fn ladder_polys() {
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let zdbs: Vec<String> = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).filter(|p| p.ends_with(".zdb")).collect();
    let want: Option<Vec<String>> = std::env::var("SOCOM_LADDER_MAPS").ok().map(|v| v.split(':').map(|s| s.to_ascii_lowercase()).collect());
    let mut files = gamez::files::Files::new(disc);
    let mut m51 = None;
    for z in &zdbs {
        let db = z.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        if want.as_ref().is_some_and(|w| !w.contains(&db)) || db.starts_with("apache") {
            continue;
        }
        if files.mount(Some(z)).is_none() {
            println!("{db}: the package not mounted");
            continue;
        }
        let mut eng = gamez::world::Engine::new();
        let Some(world) = eng.load_world(&mut files, &db).flatten() else {
            println!("{db}: LoadWorld failed");
            continue;
        };
        let mut kinds = [0usize; 8];
        count(&world.tree, &mut kinds);
        for l in &world.landmarks {
            count(l, &mut kinds);
        }
        for lib in &eng.assets.libs {
            for m in &lib.models {
                count(&m.node, &mut kinds);
            }
        }
        println!("{db}: polygons by appflags & 7 {kinds:?} (2 the ladder)");
        if db == "m51" {
            m51 = Some(kinds[2]);
        }
    }
    if want.as_ref().is_none_or(|w| w.iter().any(|x| x == "m51")) {
        assert_eq!(m51, Some(2), "M51's ladder polygons (ladderupdown's two)");
    }
}
