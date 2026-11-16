//! The port's own picture of a character (oracle ops 21, 22, 19): the reference the Rust frame
//! with characters is to be held to. A SEAL made as a mission makes one, posed, drawn by the
//! port's RenderWorld through its VU1 and gs.c, written to `~/.cache/socom-chars/` (game-derived:
//! never in a repository).
//!
//! `cargo run --release -p client --example charpic -- MAP TYPE [ANIM [T]]`, the camera
//! `EYE=x,y,z` (M51's `619,20,470` by default) looking along +x at the character 25 units out
//! and `DROP` (15) below the eye; `CONTROL=0` makes the player's SEAL (1, an AI, by default).

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (db, ty) = (
        a.get(1).map_or("m51", |s| s.as_str()).to_ascii_lowercase(),
        a.get(2).cloned().unwrap_or("m51_terror01".into()),
    );
    let anim = a.get(3).cloned().unwrap_or("seal_stand".into());
    let t: f32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let eye: Vec<f32> = std::env::var("EYE")
        .unwrap_or("619,20,470".into())
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect();
    let drop: f32 = std::env::var("DROP").ok().and_then(|s| s.parse().ok()).unwrap_or(15.0);
    let control: u32 = std::env::var("CONTROL").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut o = oracle::Oracle::open_env(&[
        ("PLAT_VU1", "1"),
        ("PLAT_GS", "1"),
        ("PLAT_VSYNC_HZ", "0"),
        ("PLAT_SCREENTEXT", "0"),
    ])
    .expect("the oracle");
    let game = format!("run/{db}.zdb");
    o.package(&game);
    o.mission_zar(&db);
    assert!(o.world(&db).unwrap().0, "{db}: no world");
    let at = [eye[0] + 25.0, eye[1] - drop, eye[2]];
    // facing the camera (turned a quarter about y)
    let mut m = oracle::IDENTITY;
    m[0] = 0.0;
    m[2] = -1.0;
    m[8] = 1.0;
    m[10] = 0.0;
    m[12..15].copy_from_slice(&at);
    let c = o.character(ty.as_bytes(), b"charpic", control, &m).expect("op 21 made nothing");
    let p = o.pose(c.index, anim.as_bytes(), t, 3).expect("op 22 refused");
    eprintln!(
        "{ty} on {db} at {at:?}: {} parts, {anim} frame {} of {}",
        c.parts.iter().flatten().count(),
        p.frame,
        p.frames
    );
    let cam = client::camera::look([eye[0], eye[1], eye[2]], [at[0], at[1] + 9.0, at[2]]);
    let img = o.world_image(&cam, 0.0, 0, 1, 2, true, true).expect("op 19 refused");
    let mut pr = gs::record::Priv::default();
    for (k, &v) in [
        gs::record::Priv::PMODE,
        gs::record::Priv::SMODE2,
        gs::record::Priv::DISPFB1,
        gs::record::Priv::DISPLAY1,
        gs::record::Priv::DISPFB2,
        gs::record::Priv::DISPLAY2,
        gs::record::Priv::BGCOLOR,
    ]
    .iter()
    .zip(&img.privr)
    {
        pr.0[*k] = v;
    }
    let r = gs::display::rect(&pr).expect("the port displays nothing");
    let mut mem = gs::mem::LocalMem::new();
    mem.load(&img.mem);
    let rgb = gs::display::read_rgb(&mem, &r);
    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".cache/socom-chars");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("port_{db}_{ty}_{anim}_{t}.png"));
    let f = std::fs::File::create(&path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), r.w, r.h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&rgb).unwrap();
    eprintln!("walk {} -> {}", img.walk, path.display());
}
