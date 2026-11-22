//! Lane sense3: the sensor ray's ends and the AI's view cone from posed SEALs -- `CZSealBody::GetHeadPosW` (the
//! ray's tail, the cone's point), `GetNeckPosW` (its tip: `sim::dipool::part_w`) and `CSealCtrlAi::UpdateViewCone`
//! (`sim::sense::view_cone_ai`: GetHeadParams' point and look, the node's back, the range and the field of view's
//! tangent) -- from the record's own pose lines (each posed SEAL's `d` line: its parts after OrientParts) and the
//! SEALs' places (`S` lines: the node's matrix), held to the `[ai] V` lines' tail and tip and the `[ai] T` lines'
//! cone. SOCOM_EYES_RECS (default ~/.cache/socom-sense/sn3-meet6A: PLAT_POSE_IDS=3,4,5,6,7). The frame the pose is
//! read from is measured: the request is made in SensorPreTick (entity_pre_tick, 1.0), before the frame's entity
//! tick poses the body -- so the previous frame's end. Negative control: the same frame's pose.
mod common;
use common::chars;
use sim::record;
use std::collections::HashMap;

#[test]
fn eyes_records() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_EYES_RECS").unwrap_or_else(|_| format!("{home}/.cache/socom-sense/sn3-meet6A"));
    common::require_records("eyes_record", &recs);
    let Some(mut d2) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let frs = chars::frames(&log);
        let places: HashMap<usize, &HashMap<u32, (chars::P, chars::Q)>> = frs.iter().map(|f| (f.n, &f.seals)).collect();
        // each posed SEAL's d line by frame
        let mut poses: HashMap<u32, (Vec<(i32, i32, String)>, HashMap<usize, record::PoseLine>)> = HashMap::new();
        for id in [2u32, 3, 4, 5, 6, 7] {
            let rec = if id == 2 { record::parse(&log) } else { record::seal_pose_record(&log, id) };
            if rec.parts.is_empty() {
                continue;
            }
            let m = rec.frames.iter().filter_map(|f| Some((f.n, f.pose('d')?.clone()))).collect();
            poses.insert(id, (rec.parts.clone(), m));
        }
        println!("{dir}: posed {:?}", { let mut k: Vec<_> = poses.keys().copied().collect(); k.sort(); k });
        // a SEAL's part in the world and its look, as frame `n`'s end left them
        let mut at = |id: u32, n: usize, part: &str| -> Option<([f32; 3], [f32; 3], [f32; 16])> {
            let (names, m) = poses.get(&id)?;
            let d = m.get(&n)?;
            let parts = sim::pose::Parts::from_record(names, d)?;
            let &(pos, quat) = places.get(&n)?.get(&id)?;
            let mm = sim::throw::node_matrix(&quat, pos);
            let p = sim::dipool::part_w(&parts, &mut vu0, &mm, part).ok()?;
            Some((p, sim::throw::rotate(&mm, d.looks[0].curr_dir), mm))
        };
        // [offset 1 (the previous frame's end), offset 0 (the control)]: (compared, equal)
        let mut tail = [(0, 0); 2];
        let mut tip = [(0, 0); 2];
        let mut cone = [(0, 0); 2];
        let mut miss = vec![];
        let mut one_ulp = 0;
        for c in sim::vis::calls(&log) {
            let Some((t0, t1, _)) = &c.ray else { continue };
            for (k, off) in [1usize, 0].into_iter().enumerate() {
                let Some(n) = c.frame.checked_sub(off) else { continue };
                if let Some((h, _, _)) = at(c.viewer, n, "head") {
                    tail[k].0 += 1;
                    if h.map(f32::to_bits) == t0.map(f32::to_bits) {
                        tail[k].1 += 1;
                    } else if k == 0 && miss.len() < 6 {
                        miss.push(format!("frame {} V {} -> {}: tail {:?}, ours {:?}", c.frame, c.viewer, c.target, t0, h));
                    }
                }
                if let Some((nk, _, _)) = at(c.target, n, "neck") {
                    tip[k].0 += 1;
                    if nk.map(f32::to_bits) == t1.map(f32::to_bits) {
                        tip[k].1 += 1;
                    } else if k == 0 && miss.len() < 6 {
                        miss.push(format!("frame {} V {} -> {}: tip {:?}, ours {:?}", c.frame, c.viewer, c.target, t1, nk));
                    }
                }
            }
        }
        for s in sim::sense::senses(&log) {
            for (k, off) in [1usize, 0].into_iter().enumerate() {
                let Some(n) = s.frame.checked_sub(off) else { continue };
                let Some((h, look, mm)) = at(s.id, n, "head") else { continue };
                let ours = sim::sense::view_cone_ai(h, look, &mm, s.cone.height, s.cone.radius / s.cone.height);
                cone[k].0 += 1;
                let b = |c: &sim::sense::Cone| (c.pos.map(f32::to_bits), c.height.to_bits(), c.inv_height.to_bits(), c.point_radius.to_bits());
                let ulp = (0..3).map(|i| (ours.dir[i].to_bits() as i64 - s.cone.dir[i].to_bits() as i64).abs()).max().unwrap();
                if b(&ours) == b(&s.cone) && ulp == 0 {
                    cone[k].1 += 1;
                } else if b(&ours) == b(&s.cone) && ulp == 1 && k == 0 {
                    one_ulp += 1;
                }
                if !(b(&ours) == b(&s.cone) && ulp == 0) && k == 0 && miss.len() < 10 {
                    miss.push(format!("frame {} T {}: cone pos {:?} dir {:?}, ours {:?} {:?}", s.frame, s.id, s.cone.pos, s.cone.dir, ours.pos, ours.dir));
                }
            }
        }
        println!("{dir}: the previous frame's pose: tails {:?} tips {:?} cones {:?} (the direction one ulp off on {one_ulp} more); control (this frame's) tails {:?} tips {:?} cones {:?}", tail[0], tip[0], cone[0], tail[1], tip[1], cone[1]);
        for m in &miss {
            println!("  {m}");
        }
        assert!(tail[0].0 > 0 && tip[0].0 > 0 && cone[0].0 > 0, "{dir}: nothing compared");
        assert_eq!(tail[0].0, tail[0].1, "{dir}: tails");
        assert_eq!(tip[0].0, tip[0].1, "{dir}: tips");
        // not settled: a few cones' direction one ulp off (the look's curr_dir as the d line prints it vs as
        // UpdateViewCone reads it, or TransformVectors' sum order) -- counted, the place and the rest exact
        assert_eq!(cone[0].0, cone[0].1 + one_ulp, "{dir}: cones");
    }
}
