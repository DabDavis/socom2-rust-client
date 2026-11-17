//! A map set's AI-map regions in world units (each map's box, every region's corner cell and the
//! rectangle it covers): a pad script's target. `regions [DB]` (default m51).
fn main() {
    let db = std::env::args().nth(1).unwrap_or("m51".into());
    let disc = oracle::disc().expect("disc");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with(&format!("/{db}.zdb"))).unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).unwrap();
    let maps = sim::aimap::AiMaps::load(&mut files, &db, &ovl.zsealetc).unwrap();
    for m in maps.maps() {
        println!("map {} {:?}: x {}..{} z {}..{} y {}..{}, {}x{} cells of {} x {}", m.id, m.name, m.min[0], m.max[0], m.min[2], m.max[2], m.min[1], m.max[1], m.nx, m.ny, m.dx, m.dy);
        for r in &m.regions {
            let x0 = m.min[0] + r.loc.x as f32 * m.dx;
            let z0 = m.min[2] + r.loc.y as f32 * m.dy;
            println!(
                "  {:16} kind {:2} cell ({},{}) {}x{}: x {:.1}..{:.1} z {:.1}..{:.1}",
                r.name, r.kind, r.loc.x, r.loc.y, r.dx, r.dy, x0, x0 + r.dx as f32 * m.dx, z0, z0 + r.dy as f32 * m.dy
            );
        }
    }
}
