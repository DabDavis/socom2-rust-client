//! Lane M11: every map set on the disc read whole by `sim::aimap` (`ReadMapSet`: each map's tables,
//! the readers' scripts, the graphs, the layers, then the set's graph and spores) -- the structural
//! check: the reading must end on the file's own end, map set by map set. SKIP without the disc.
#[test]
fn every_map_set_ends_on_its_file() {
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let zdbs: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb") && (p.contains("/m") || p.contains("/mp")))
        .collect();
    let mut files = gamez::files::Files::new(disc);
    let (mut sets, mut maps, mut regions, mut bad) = (0, 0, 0, vec![]);
    for z in &zdbs {
        let db = z.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        if files.mount(Some(z)).is_none() {
            continue;
        }
        let dir = if db.starts_with("mp") { "mp" } else { "sp" };
        let Some(b) = files.open(&format!("/run/{dir}/{db}/aimaps.mps")) else { continue };
        match sim::aimap::AiMaps::parse(&b, 0.75) {
            Ok(m) => {
                sets += 1;
                maps += m.maps().count();
                regions += m.maps().map(|x| x.regions.len()).sum::<usize>();
                assert_eq!(m.maps().count(), m.count as usize);
            }
            Err(e) => bad.push(format!("{db}: {e}")),
        }
    }
    println!("{sets} map sets, {maps} maps, {regions} regions read to their files' ends; refused: {bad:?}");
    assert!(bad.is_empty(), "{bad:?}");
    assert!(sets > 0);
}
