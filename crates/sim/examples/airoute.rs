//! A route over the AI map's walkable cells (map 0: on a run, traversable, a step of no more than
//! CLIMB units up or down) from one point to another, kept AVOID units from the points listed:
//! `airoute X0 Z0 X1 Z1 [CLIMB] [AVOID x,z ...]` -- a pad script's plan; prints the turns.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let p = |i: usize| a[i].parse::<f32>().unwrap();
    let (x0, z0) = (p(0), p(1));
    let (x1, z1) = (a[2].parse::<f32>().unwrap_or(0.0), a[3].parse::<f32>().unwrap_or(0.0));
    let climb = a.get(4).map_or(6.5, |s| s.parse().unwrap());
    let avoid_r = a.get(5).map_or(0.0, |s| s.parse().unwrap());
    let avoid: Vec<(f32, f32)> = a.iter().skip(6).map(|s| {
        let v: Vec<f32> = s.split(',').map(|x| x.parse().unwrap()).collect();
        (v[0], v[1])
    }).collect();
    let disc = oracle::disc().expect("disc");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).unwrap();
    let maps = sim::aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).unwrap();
    let m = maps.map(0).unwrap();
    let s = m.location([x0, 0.0, z0]).unwrap();
    // X1 a region's name: any of its cells
    let goal = a[2].parse::<f32>().is_err().then(|| maps.region_named(&a[2]).unwrap().clone());
    let mut t = if let Some(r) = &goal { r.loc } else { m.location([x1, 0.0, z1]).unwrap() };
    let key = |l: sim::aimap::Loc| (l.y * m.nx + l.x) as usize;
    let ok = |l: sim::aimap::Loc| -> Option<u32> {
        if !m.on_run(l) { return None; }
        let c = m.cell(l)?;
        if !sim::aimap::Map::traversable(c) { return None; }
        let cx = m.min[0] + (l.x as f32 + 0.5) * m.dx;
        let cz = m.min[2] + (l.y as f32 + 0.5) * m.dy;
        if avoid.iter().any(|&(ax, az)| (cx - ax).hypot(cz - az) < avoid_r) { return None; }
        Some(c)
    };
    // Dijkstra with diagonal cost 1.414
    let n = (m.nx * m.ny) as usize;
    let mut dist = vec![f32::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut heap = std::collections::BinaryHeap::new();
    dist[key(s)] = 0.0;
    heap.push((std::cmp::Reverse(0u64), s.x, s.y));
    while let Some((std::cmp::Reverse(d), x, y)) = heap.pop() {
        let l = sim::aimap::Loc { map: 0, x, y };
        let k = key(l);
        if d as f32 / 1000.0 > dist[k] { continue; }
        if l == t || goal.as_ref().is_some_and(|r| r.contains(l)) { t = l; break; }
        let Some(c) = ok(l).or(if l == s { m.cell(l) } else { None }) else { continue };
        for dir in 0..8u32 {
            let Some((l2, c2)) = m.neighbor(l, dir) else { continue };
            if ok(l2).is_none() || (m.altitude(c2) - m.altitude(c)).abs() > climb { continue; }
            let nd = dist[k] + if dir % 2 == 1 { 1.414 } else { 1.0 };
            let k2 = key(l2);
            if nd < dist[k2] {
                dist[k2] = nd;
                prev[k2] = k;
                heap.push((std::cmp::Reverse((nd * 1000.0) as u64), l2.x, l2.y));
            }
        }
    }
    if prev[key(t)] == usize::MAX {
        let reached = dist.iter().filter(|d| d.is_finite()).count();
        let (mut bx, mut bd) = (0usize, f32::INFINITY);
        for (k, d) in dist.iter().enumerate() {
            if d.is_finite() {
                let (x, z) = ((k as u32 % m.nx) as f32 * m.dx + m.min[0], (k as u32 / m.nx) as f32 * m.dy + m.min[2]);
                let e = (x - x1).hypot(z - z1);
                if e < bd { bd = e; bx = k; }
            }
        }
        println!("no route: start {s:?} cell {:?} on run {}, end {t:?} cell {:?} on run {}; {reached} cells reached, the nearest {:.0} from the end at ({:.0}, {:.0})",
            m.cell(s).map(|c| format!("{c:#x}")), m.on_run(s), m.cell(t).map(|c| format!("{c:#x}")), m.on_run(t), bd,
            (bx as u32 % m.nx) as f32 * m.dx + m.min[0], (bx as u32 / m.nx) as f32 * m.dy + m.min[2]);
        return;
    }
    let mut path = vec![key(t)];
    while *path.last().unwrap() != key(s) { path.push(prev[*path.last().unwrap()]); }
    path.reverse();
    let pos = |k: usize| (m.min[0] + ((k as u32 % m.nx) as f32 + 0.5) * m.dx, m.min[2] + ((k as u32 / m.nx) as f32 + 0.5) * m.dy);
    let mut last = (0i64, 0i64);
    for w in path.windows(2) {
        let d = ((w[1] % m.nx as usize) as i64 - (w[0] % m.nx as usize) as i64, (w[1] / m.nx as usize) as i64 - (w[0] / m.nx as usize) as i64);
        if d != last { let (x, z) = pos(w[0]); println!("at ({x:.0}, {z:.0}): heading x{:+} z{:+}", d.0, d.1); last = d; }
    }
    println!("end ({x1}, {z1}), {:.0} cells", dist[key(t)]);
}
