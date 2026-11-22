//! The port's own picture of a character (oracle ops 25, 26, 19): the reference the Rust frame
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
    // "-": no script, the creation pose (op 26 with no anim)
    let anim = if anim == "-" { String::new() } else { anim };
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
    let c = o.character(ty.as_bytes(), b"charpic", control, &m).expect("op 25 made nothing");
    let pose = o.pose(c.index, anim.as_bytes(), t, 7).expect("op 26 refused");
    eprintln!(
        "{ty} on {db} at {at:?}: {} parts, {anim} frame {} of {}",
        c.parts.iter().flatten().count(),
        pose.frame,
        pose.frames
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

    // the same SEAL and camera drawn here: client::seals and Pipeline::world_frame (CPU GS model)
    let mut disc = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut f = gamez::files::Files::new(oracle::disc().unwrap());
    f.mount(Some(&game)).unwrap();
    let mut e = gamez::world::Engine::new();
    let mut w = e.load_world(&mut f, &db).unwrap().unwrap();
    let boundary = gamez::world::dyntex_boundary(&mut f, &db);
    let rdr = gamez::chars::read_rdr(&mut f, b"character.rdr").unwrap();
    let mut cast = gamez::chars::Cast::open(&rdr);
    cast.motion = gamez::motion::Motion::load(&mut f, &db);
    let builtin = client::seals::anim_type_names(&ovl).unwrap();
    cast.animsets = gamez::animset::AnimSets::load(&mut f, &builtin, cast.motion.as_ref().unwrap());
    let ty_i = cast.chars.find(ty.as_bytes()).expect("the type");
    let mut p = client::pipeline::Pipeline::new(&ovl).unwrap();
    p.gs.rasterize = true;
    let tm = client::textures::TexMgr::new(&e.assets, boundary).unwrap();
    p.set_textures(Box::new(tm), &e.assets);
    let ctl = if control == 0 {
        gamez::chars::Control::Player
    } else {
        gamez::chars::Control::Ai
    };
    let placed = client::seals::spawn(
        &mut cast,
        &mut e.assets,
        &mut w,
        &mut [&mut p],
        ty_i,
        b"charpic",
        ctl,
        &m,
        (!anim.is_empty()).then(|| (anim.as_bytes(), t)),
    )
    .expect("spawned");
    let differ = placed
        .seal
        .parts
        .iter()
        .zip(&pose.parts)
        .filter(|(a, b)| match (a, b) {
            (Some(a), Some(b)) => a.known && (a.pos, a.rot) != (b.pos, b.rot),
            _ => false,
        })
        .count();
    eprintln!("this side's parts against op 26's: {differ} differ");
    for _ in 0..2 {
        let st = p.world_frame(&w, &e.assets, &cam, 0.0, 0);
        if let Some(why) = st.refused {
            eprintln!("this side refused: {why}");
        }
    }
    let r = p.display().expect("nothing displayed");
    let rgb2 = gs::display::read_rgb(&p.gs.mem, &r);
    let same = rgb2 == rgb;
    let dir = dir.join("rust");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("rust_{db}_{ty}_{anim}_{t}.png"));
    let f = std::fs::File::create(&path).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), r.w, r.h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&rgb2).unwrap();
    eprintln!(
        "this side -> {} ({})",
        path.display(),
        if same { "the same picture" } else { "DIFFERS from the port's" }
    );
}
