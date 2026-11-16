//! The characters against the oracle's ops 21 and 22, a fresh oracle per map (op 14 does not
//! unload a world a SEAL was made in): character.rdr's types, and every type whose model the
//! map's world holds made as a mission makes it and posed. `CHARS_MAPS` ("all", or "m51,mp1",
//! the default). SKIPs without the oracle or the disc.

use gamez::chars::{BodyIds, Characters};
use gamez::files::Files;

fn maps(f: &Files) -> Vec<String> {
    let mut all: Vec<String> = f
        .disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && !p.ends_with("apache00.zdb"))
        .collect();
    all.sort();
    let want = std::env::var("CHARS_MAPS").unwrap_or_else(|_| "m51,mp1".into());
    if want == "all" {
        return all;
    }
    let names: Vec<&str> = want.split(',').collect();
    all.into_iter()
        .filter(|p| names.iter().any(|n| p.rsplit('/').next().unwrap().trim_end_matches(".zdb") == *n))
        .collect()
}

#[test]
fn every_character_type() {
    let Some(disc) = oracle::disc() else { return };
    let mut f = Files::new(disc);
    let Some(rdr) = gamez::chars::read_rdr(&mut f, b"character.rdr") else {
        panic!("no character.rdr")
    };
    let mut ids = BodyIds::default();
    let chars = Characters::open(&rdr, &mut ids);
    let mut e = gamez::world::Engine::new();
    let (mut nmaps, mut ntypes, mut nheld) = (0, 0, 0);
    for game in maps(&f) {
        let Some(mut o) = oracle::Oracle::open() else { return };
        let db = game.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        f.mount(Some(&game)).unwrap();
        o.package(&game);
        o.mission_zar(&db);
        assert!(o.world(&db).unwrap().0, "{db}: the oracle's world");
        let w = e.load_world(&mut f, &db).unwrap().unwrap();
        assert!(w.loaded);
        let theirs = o.character_types().expect("op 21's types");
        assert_eq!(theirs.len(), chars.types.len(), "{db}: the type count");
        for (t, m) in theirs.iter().zip(&chars.types) {
            assert_eq!(t.name.as_deref(), Some(m.name.as_slice()), "{db}: a type's name");
            assert_eq!(t.model, m.model_name, "{db}:{}: model", String::from_utf8_lossy(&m.name));
            assert_eq!(
                t.texture,
                m.texture_asset,
                "{db}:{}: texture asset",
                String::from_utf8_lossy(&m.name)
            );
            let held = m.model_name.as_deref().is_some_and(|n| e.assets.find_model(n).is_some());
            assert_eq!(t.held, held, "{db}:{}: held", String::from_utf8_lossy(&m.name));
            nheld += held as usize;
        }
        ntypes += theirs.len();
        nmaps += 1;
    }
    eprintln!("character types: {nmaps} maps, {ntypes} types, {nheld} held by their worlds -- equal");
}
