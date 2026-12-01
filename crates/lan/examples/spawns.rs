//! (lane n21) `spawns DB`: `func_002B8100`'s spawn (lan::seal::spawn_matrix) for kinds 0-3 and clients 0-3 on a map.
fn main() {
    let db = std::env::args().nth(1).unwrap_or("mp2".into());
    let mut disc = oracle::disc().expect("the disc");
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with(&format!("/{db}.zdb"))).expect("the map's package");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let maps = sim::aimap::AiMaps::load(&mut files, &db, &ovl.zsealetc).expect("aimaps.mps");
    for kind in 0..4 {
        for client in 0..4 {
            if let Some(m) = lan::seal::spawn_matrix(&maps, kind, client) {
                println!("kind {kind} client {client}: pos {:?} facing {:?}", &m[12..15], &m[8..11]);
            }
        }
    }
}
