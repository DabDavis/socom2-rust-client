//! The ground's drops around a point (the altitude query, highest hit, on a grid): where a SEAL
//! running off would fall. `drops X Z [R] [STEP] [MIN]`.
fn main() {
    let a: Vec<f32> = std::env::args().skip(1).map(|x| x.parse().unwrap()).collect();
    let (cx, cz) = (a[0], a[1]);
    let r = *a.get(2).unwrap_or(&600.0);
    let st = *a.get(3).unwrap_or(&4.0);
    let min = *a.get(4).unwrap_or(&20.0);
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().unwrap();
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).unwrap();
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).unwrap();
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    let mut h = |x: f32, z: f32| -> Option<f32> {
        let mut s = sim::collide::Set {
            word0: 0x40000,
            tail: [x, 50000.0, z],
            tip: [x, -50000.0, z],
            buf: 256,
            mask: !0,
            ignore: None,
            hits: vec![],
        };
        col.altitude(&mut vu0, &mut s, std::ptr::null());
        s.hits
            .iter()
            .map(|h| h.pos[1])
            .fold(None, |m: Option<f32>, y| Some(m.map_or(y, |m| m.max(y))))
    };
    // straight runs from the centre: per heading, march by `st`; blocked by a rise steeper than
    // max_slope; the first drop deeper than `min` (r: the run's length)
    let climb = st * 50f32.to_radians().tan();
    for k in 0..72 {
        let a = (k as f32 * 5.0).to_radians();
        let (dx, dz) = (a.sin(), a.cos());
        let mut y = h(cx, cz).unwrap();
        let mut t = st;
        while t < r {
            let (x, z) = (cx + dx * t, cz + dz * t);
            let Some(y2) = h(x, z) else { break };
            if y2 - y > climb {
                println!(
                    "heading {:3} deg (x {dx:+.3} z {dz:+.3}): blocked at {t:.0} ({x:.1}, {z:.1}) rise {:.1}",
                    k * 5,
                    y2 - y
                );
                break;
            }
            if y - y2 > min {
                println!(
                    "heading {:3} deg (x {dx:+.3} z {dz:+.3}): DROP {:.1} at {t:.0} ({x:.1}, {z:.1}) from y {y:.1}",
                    k * 5,
                    y - y2
                );
                break;
            }
            y = y2;
            t += st;
        }
    }
}
