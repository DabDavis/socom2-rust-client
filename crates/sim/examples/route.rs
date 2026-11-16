//! A walkable route over the ground (the altitude query's highest hit on a grid; steps no steeper
//! than max_slope's 50 degrees) from one point to another, its turns printed: a pad script's plan.
//! `route X0 Z0 X1 Z1 [STEP]`.
fn main() {
    let a: Vec<f32> = std::env::args().skip(1).map(|x| x.parse().unwrap()).collect();
    let (x0, z0, x1, z1) = (a[0], a[1], a[2], a[3]);
    let st = *a.get(4).unwrap_or(&4.0);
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
    let pad = 150.0;
    let (lx, lz) = (x0.min(x1) - pad, z0.min(z1) - pad);
    let nx = ((x0.max(x1) + pad - lx) / st) as usize + 1;
    let nz = ((z0.max(z1) + pad - lz) / st) as usize + 1;
    let g: Vec<Option<f32>> = (0..nx * nz)
        .map(|k| h(lx + (k / nz) as f32 * st, lz + (k % nz) as f32 * st))
        .collect();
    let climb = st * 50f32.to_radians().tan();
    let idx = |x: f32, z: f32| ((x - lx) / st).round() as usize * nz + ((z - lz) / st).round() as usize;
    let (s, t) = (idx(x0, z0), idx(x1, z1));
    let mut prev = vec![usize::MAX; nx * nz];
    prev[s] = s;
    let mut q = std::collections::VecDeque::from([s]);
    while let Some(k) = q.pop_front() {
        if k == t {
            break;
        }
        let (i, j) = ((k / nz) as i64, (k % nz) as i64);
        let y = g[k].unwrap();
        for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= nx as i64 || b >= nz as i64 {
                continue;
            }
            let k2 = a as usize * nz + b as usize;
            let Some(y2) = g[k2] else { continue };
            let lim = if di != 0 && dj != 0 { climb * 1.414 } else { climb };
            if (y2 - y).abs() <= lim && prev[k2] == usize::MAX {
                prev[k2] = k;
                q.push_back(k2);
            }
        }
    }
    if prev[t] == usize::MAX {
        println!("no route");
        return;
    }
    let mut path = vec![t];
    while *path.last().unwrap() != s {
        path.push(prev[*path.last().unwrap()]);
    }
    path.reverse();
    let mut last_dir = (0i64, 0i64);
    for w in path.windows(2) {
        let d = ((w[1] / nz) as i64 - (w[0] / nz) as i64, (w[1] % nz) as i64 - (w[0] % nz) as i64);
        if d != last_dir {
            let k = w[0];
            println!(
                "at ({:.1}, {:.1}) y {:.1}: heading x{:+} z{:+}",
                lx + (k / nz) as f32 * st,
                lz + (k % nz) as f32 * st,
                g[k].unwrap(),
                d.0,
                d.1
            );
            last_dir = d;
        }
    }
    println!("end ({x1}, {z1}) y {:?}, {} cells", g[t], path.len());
}
