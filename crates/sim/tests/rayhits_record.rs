//! Lane sense3: the sensor ray's hits computed -- each `[ai] V` line's ray (the pool's registered request: type 2,
//! every region, character hits off, the viewer's node ignored) put to the loaded world's delayed batch
//! (`sim::collide::Collide::batch`), its hits held to the line's (point bit for bit, node, material byte), then
//! func_0060B120's line left (`sim::vis::line_left` over OUR hits) held to the line's `b`. SOCOM_RAYHITS_RECS
//! (default ~/.cache/socom-sense/sn3-meet6A, sn2-meet6E). The SEALs' bodies are not in the walk (SetCharacterHits
//! (false): no record's V hit names a SEAL's node). Negative control: the ray asked with characters' bit on is
//! vacuous here (no bodies in the grid); instead the ray's tip moved 1 unit up -- its hits then differ.
mod common;
use sim::{collide, vis};

#[test]
fn rayhits_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_RAYHITS_RECS")
        .unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A:{home}/.cache/socom-sense/sn2-meet6E"));
    common::require_records("rayhits_record", &recs);
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials.rdr");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let mut col = collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let (mut n, mut hits_ok, mut left_n, mut left_ok, mut refused, mut ctl) = (0, 0, 0, 0, 0, 0);
        let mut miss = vec![];
        let mut lost = std::collections::BTreeMap::new();
        let mut extra = std::collections::BTreeMap::new();
        let ask = |col: &mut collide::Collide, vu0: &mut sim::body::Vu0, rays: &[([f32; 3], [f32; 3])]| -> Vec<Vec<vis::Hit>> {
            let mut s: Vec<_> = rays
                .iter()
                .map(|&(tail, tip)| collide::Set { word0: 2, tail, tip, buf: sim::dipool::HITS, mask: u32::MAX, ignore: None, hits: vec![] })
                .collect();
            let ign = vec![std::ptr::null(); s.len()];
            col.batch(vu0, &mut s, &ign);
            s.iter()
                .map(|s| {
                    s.hits
                        .iter()
                        .map(|h| vis::Hit { pos: h.pos, material: h.material() as i32, node: String::from_utf8_lossy(&h.node).into_owned(), seal: 0, under: false })
                        .collect()
                })
                .collect()
        };
        // the frame's rays asked in one batch, as the pool's registered requests are (the frame's other delayed sets
        // are not in it: they could only add cells to the walk)
        let calls = vis::calls(&log);
        let mut batch: Vec<Option<Vec<vis::Hit>>> = vec![None; calls.len()];
        let mut i = 0;
        while i < calls.len() {
            let f = calls[i].frame;
            let mut j = i;
            while j < calls.len() && calls[j].frame == f {
                j += 1;
            }
            let idx: Vec<usize> = (i..j).filter(|&k| calls[k].ray.is_some()).collect();
            let rays: Vec<_> = idx.iter().map(|&k| { let r = calls[k].ray.as_ref().unwrap(); (r.0, r.1) }).collect();
            for (k, h) in idx.into_iter().zip(ask(&mut col, &mut vu0, &rays)) {
                batch[k] = Some(h);
            }
            i = j;
        }
        // lane sense3's records: the pool's registered rays of each pre-tick (`[sn] P a`, those holding a DiIntersect,
        // in index order) asked as one batch -- every pool ray of the frame, V line or not
        let mut pooled: std::collections::HashMap<(usize, [u32; 3], [u32; 3]), Vec<vis::Hit>> = Default::default();
        if log.contains("[sn] P a ") {
            let mut frame = 0usize;
            for l in log.lines() {
                if let Some(r) = l.strip_prefix("[sim] F ") {
                    frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                    continue;
                }
                if !l.starts_with("[sn] P a ") {
                    continue;
                }
                let mut rays = vec![];
                for g in l.split(" | ").skip(1) {
                    let t: Vec<&str> = g.split_whitespace().collect();
                    if t.get(14) != Some(&"di") {
                        continue;
                    }
                    let f = |i: usize| sim::record::hexf(t[i]).unwrap();
                    rays.push((t[2].parse::<i32>().unwrap(), [f(8), f(9), f(10)], [f(11), f(12), f(13)]));
                }
                rays.sort_by_key(|r| r.0);
                let rr: Vec<_> = rays.iter().map(|r| (r.1, r.2)).collect();
                for (r, h) in rays.iter().zip(ask(&mut col, &mut vu0, &rr)) {
                    pooled.insert((frame, r.1.map(f32::to_bits), r.2.map(f32::to_bits)), h);
                }
            }
            for (k, c) in calls.iter().enumerate() {
                if let Some((tail, tip, _)) = &c.ray {
                    batch[k] = pooled.get(&(c.frame, tail.map(f32::to_bits), tip.map(f32::to_bits))).cloned().or(batch[k].take());
                }
            }
        }
        println!("{dir}: rays from the pool's pre-tick lines {}", pooled.len());
        let mut alone = 0;
        let key = |h: &vis::Hit| (h.pos.map(f32::to_bits), h.material, h.node.clone());
        for (ci, c) in calls.iter().enumerate() {
            let Some((tail, tip, want)) = &c.ray else { continue };
            n += 1;
            let ours = batch[ci].clone().unwrap();
            let mut one: Vec<_> = ask(&mut col, &mut vu0, &[(*tail, *tip)])[0].iter().map(key).collect();
            let mut a: Vec<_> = ours.iter().map(key).collect();
            let mut b: Vec<_> = want.iter().map(key).collect();
            a.sort();
            b.sort();
            one.sort();
            alone += (one != b) as usize;
            if a == b {
                hits_ok += 1;
            } else {
                for h in &b {
                    if !a.contains(h) {
                        *lost.entry(h.2.clone()).or_insert(0usize) += 1;
                    }
                }
                for h in &a {
                    if !b.contains(h) {
                        *extra.entry(h.2.clone()).or_insert(0usize) += 1;
                    }
                }
            }
            if a != b && miss.len() < 6 {
                miss.push(format!("frame {} V {} -> {}: hits {:?}\n  ours {:?}", c.frame, c.viewer, c.target, b, a));
            }
            match vis::line_left(*tail, &ours, &mats) {
                Ok(v) => {
                    left_n += 1;
                    if v.to_bits() == c.b120.to_bits() {
                        left_ok += 1;
                    }
                }
                Err(_) => refused += 1,
            }
            let up = [tip[0], tip[1] + 1.0, tip[2]];
            let mut cc: Vec<_> = ask(&mut col, &mut vu0, &[(*tail, up)])[0].iter().map(key).collect();
            cc.sort();
            ctl += (cc != b) as usize;
        }
        println!("{dir}: V rays {n}: hits {hits_ok} agree; line left {left_ok}/{left_n} (refused {refused}); control (tip 1 up) differs on {ctl}; each ray asked alone differs on {alone}");
        println!("  hits the record has, not ours, by node: {lost:?}; ours not the record's: {extra:?}");
        for m in &miss {
            println!("  {m}");
        }
        if n == 0 {
            continue;
        }
        assert_eq!(hits_ok, n, "{dir}: hits");
        assert_eq!(left_ok, left_n, "{dir}: line left");
    }
}
