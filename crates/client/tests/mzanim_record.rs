//! The mission's ZAnim against the port's record (lane M9): `client::mzanim` run walk by walk over
//! socom-port's `tools/mstart_record.sh` run (PLAT_ZANIM_TRACE=4 with PLAT_ZANIM_REC=1: `[fe] C/R/T/v`,
//! `[ms] Ep`, `[ms] I`), every walk's lines equal per anim and in the walk's order, the drop arrow's
//! instance equal to `[ms] I`, the post effect's words equal to `[ms] Ep` -- and two negative
//! controls: each walk given the next walk's dT diverges; the ring a frame late leaves the post
//! effect unequal. MZ_RECS (colon-separated) names the records, default
//! ~/.cache/socom-mstart/rec18v (made by `PAD=test/mstart_walk.pad RUN_TIMEOUT=12000
//! tools/mstart_record.sh ~/.cache/socom-mstart/rec18v <fields 8000-11902 every 300>`, ~3 h).
//! Missing records FAIL the test (SIM_ALLOW_SKIP=1: a skip).

struct Run {
    walks: usize,
    agreed: usize,
    lines: usize,
    inst_eq: usize,
    inst_bad: usize,
    post_eq: usize,
    post_bad: usize,
    err: Option<String>,
    p: client::mzanim::PStats,
}

fn run(dir: &std::path::Path, shift: bool, stale: bool) -> Option<Run> {
    let disc = oracle::disc()?;
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb"))?;
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game))?;
    let mz = ui::zanim::load(&mut files, "/run/sp/m51/mzanim.zar")?;
    let cz = ui::zanim::load(&mut files, "/run/czanim.zar")?;
    let mut eng = gamez::world::Engine::new();
    let mut world = eng.load_world(&mut files, "m51").flatten()?;
    let log = dir.join("run.log");
    let valves = client::mzanim::read_fe_valves(&log).ok()?;
    let mut m = client::mzanim::Mission::new(&mz, &cz, &valves, &mut world.tree, &mut eng.assets);
    {
        let mut d2 = oracle::disc()?;
        let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).ok()?;
        m.set_image(&ovl.ftscore);
    }
    let rec = client::mzanim::read_record(&log, &m.names).ok()?;
    let mut r = Run { walks: rec.len(), agreed: 0, lines: 0, inst_eq: 0, inst_bad: 0, post_eq: 0, post_bad: 0, err: None, p: Default::default() };
    for (k, f) in rec.iter().enumerate() {
        let mut f = f.clone();
        if shift && let Some(n) = rec.get(k + 1) {
            f.dt = n.dt;
        }
        if let Err(e) = m.tick(&mut world.tree, &mut eng.assets, &f) {
            r.err = Some(format!("walk {k} (frame {}): {e}", f.frame));
            break;
        }
        r.agreed += 1;
        r.lines += f.lines.len();
        if !f.zinst.is_empty() || !m.nodes.added.is_empty() {
            let (e, b) = client::mzanim::compare_instances(&world.tree, &f);
            r.inst_eq += e;
            r.inst_bad += b.len();
        }
        if let Some(ep) = &f.ep {
            let ring = if stale { rec.get(k.wrapping_sub(1)).and_then(|p| p.ep.as_ref()).map_or(ep.ring, |p| p.ring) } else { ep.ring };
            m.effect.tick_with(&ring, ep.ring_index, ep.frame_time, None, Some(f32::from_bits(ep.after[13])));
            if m.effect.differs(&ep.after).is_empty() {
                r.post_eq += 1;
            } else {
                r.post_bad += 1;
            }
        }
    }
    r.p = m.pstats.clone();
    Some(r)
}

#[test]
fn mzanim_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("MZ_RECS").unwrap_or(format!("{home}/.cache/socom-mstart/rec18v"));
    let present: Vec<&str> = recs.split(':').filter(|d| std::path::Path::new(&format!("{d}/run.log")).exists()).collect();
    if present.is_empty() {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: mzanim_record: none of its records ({recs}) exist (SIM_ALLOW_SKIP=1)");
            return;
        }
        panic!("mzanim_record: none of its records exist ({recs}); make one (see the test's header) or set SIM_ALLOW_SKIP=1");
    }
    for d in present {
        let dir = std::path::Path::new(d);
        let Some(r) = run(dir, false, false) else {
            println!("SKIP: no disc");
            return;
        };
        println!(
            "{d}: {} of {} walks agree ({} lines), instances {} nodes equal / {} differ, post effect {} equal / {} differ; {:?}",
            r.agreed, r.walks, r.lines, r.inst_eq, r.inst_bad, r.post_eq, r.post_bad, r.err
        );
        assert_eq!(r.agreed, r.walks, "{d}: {:?}", r.err);
        assert!(r.inst_eq > 0 && r.inst_bad == 0, "{d}: the instances");
        assert!(r.post_eq > 0 && r.post_bad == 0, "{d}: the post effect");
        // the particles (lane M10): every source tick's words and draws, every frame's buffer, the
        // rand stream's census at every overlay
        let p = &r.p;
        println!(
            "{d}: particles: source ticks before {}/{} after {}/{} draws {}/{}; buffer {} frames equal / {} differ, {} elements equal / {} differ; overlay's place {}/{} (others fed {}); {:?}",
            p.before.0, p.before.0 + p.before.1, p.after.0, p.after.0 + p.after.1, p.draws.0, p.draws.0 + p.draws.1,
            p.frames.0, p.frames.1, p.elems.0, p.elems.1, p.zr.0, p.zr.0 + p.zr.1, p.others_fed, &p.first[..p.first.len().min(5)]
        );
        assert!(p.before.0 > 0 && p.before.1 == 0 && p.after.1 == 0 && p.draws.1 == 0 && p.refused == 0, "{d}: the sources' ticks");
        assert!(p.frames.0 > 0 && p.frames.1 == 0 && p.elems.1 == 0 && p.elems_unknown == 0, "{d}: the particle buffer");
        assert!(p.zr.0 > 0 && p.zr.1 == 0, "{d}: the rand census");
        // negative controls: the instance list appended at its tail; the perturbations drawn out of
        // order; a distance-interval source's phase by time (each set alone, in turn)
        for nc in ["tail", "order", "dist"] {
            unsafe { std::env::set_var("MZ_NC", nc) };
            let n = run(dir, false, false).unwrap();
            unsafe { std::env::remove_var("MZ_NC") };
            println!("{d}: negative control {nc}: buffer elements {} equal / {} differ, source ticks after {} differ", n.p.elems.0, n.p.elems.1, n.p.after.1);
            assert!(n.p.elems.1 > 0, "{d}: the {nc} control should differ");
        }
        let n = run(dir, true, false).unwrap();
        println!("{d}: negative control, each walk the next walk's dT: {} of {} walks ({:?})", n.agreed, n.walks, n.err);
        assert!(n.agreed < n.walks, "{d}: the dT control should diverge");
        let n = run(dir, false, true).unwrap();
        println!("{d}: negative control, the ring a frame late: {} of {} post ticks differ", n.post_bad, n.post_bad + n.post_eq);
        assert!(n.post_bad > 0, "{d}: the stale ring should differ");
    }
}
