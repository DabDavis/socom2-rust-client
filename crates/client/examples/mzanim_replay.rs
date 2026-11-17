//! `mzanim_replay REC_DIR [FRAMES]` (lane M9): the mission's ZAnim (`client::mzanim`) run walk by
//! walk against the port's record (socom-port `tools/mstart_record.sh`'s run.log): every `[fe] C`
//! line per anim, the instances' trees against `[ms] I`, the post effect against `[ms] Ep` / `[ms] E`.
//! MZ_FEED=hex,hex: command types fed although modelled (negative controls); MZ_DT=shift: each walk
//! given the next walk's dT (a timing control); MZ_VERBOSE=1 every walk's counts.
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("REC_DIR"));
    let max: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let disc = oracle::disc().expect("disc");
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    let mz = ui::zanim::load(&mut files, "/run/sp/m51/mzanim.zar").expect("mzanim");
    let cz = ui::zanim::load(&mut files, "/run/czanim.zar").expect("czanim");
    let mut eng = gamez::world::Engine::new();
    let mut world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let valves = client::mzanim::read_fe_valves(&dir.join("run.log")).expect("run.log");
    let mut m = client::mzanim::Mission::new(&mz, &cz, &valves, &mut world.tree, &mut eng.assets);
    m.feed_types = std::env::var("MZ_FEED")
        .map(|v| v.split(',').filter_map(|x| u16::from_str_radix(x, 16).ok()).collect())
        .unwrap_or_default();
    let t0 = std::time::Instant::now();
    let rec = client::mzanim::read_record(&dir.join("run.log"), &m.names).expect("run.log");
    eprintln!("[mz] {} walks read ({:.1} s); {} anims in the mission's sets", rec.len(), t0.elapsed().as_secs_f32(), m.names.len());
    let verbose = std::env::var_os("MZ_VERBOSE").is_some();
    let shift = std::env::var("MZ_DT").is_ok_and(|v| v == "shift");
    let (mut ieq, mut ibad, mut iframes) = (0usize, 0usize, 0usize);
    let (mut peq, mut pbad, mut prefused) = (0usize, 0usize, 0usize);
    let mut ran = 0;
    for (k, f) in rec.iter().enumerate().take(max) {
        let mut f = f.clone();
        if shift {
            if let Some(n) = rec.get(k + 1) {
                f.dt = n.dt;
            }
        }
        if let Err(e) = m.tick(&mut world.tree, &mut eng.assets, &f) {
            println!("[mz] walk {k} (frame {}): {e}", f.frame);
            break;
        }
        ran += 1;
        // the instances (lane M8's [ms] I: before RenderWorld, after the walk)
        if !f.zinst.is_empty() || !m.nodes.added.is_empty() {
            let (e, b) = client::mzanim::compare_instances(&world.tree, &f);
            iframes += 1;
            ieq += e;
            if !b.is_empty() && ibad < 10 {
                println!("[mz] frame {}: instances differ: {}", f.frame, b.join("; "));
            }
            ibad += b.len();
        }
        // the post effect's tick (after the world frame) with the ring as the tick found it
        if let Some(ep) = &f.ep {
            let d = m.effect.differs(&ep.before);
            if !d.is_empty() && pbad < 10 {
                pbad += 1;
                println!("[mz] frame {}: the effect before its tick differs in words {d:?}: here {:08x?} there {:08x?}", f.frame, m.effect.words(), ep.before);
            }
            // MZ_POST=stale: the ring a frame late (a negative control)
            let ring = if std::env::var("MZ_POST").is_ok_and(|v| v == "stale") {
                rec.get(k.wrapping_sub(1)).and_then(|p| p.ep.as_ref()).map_or(ep.ring, |p| p.ring)
            } else {
                ep.ring
            };
            // the target unset (the level at or past m_4, m_24 clear): refused, m_34 then the
            // record's (MZ_POST=zero: the unset target taken as 0.0, the port's stack word)
            let unset = std::env::var("MZ_POST").is_ok_and(|v| v == "zero").then_some(0.0f32);
            let fed = Some(f32::from_bits(ep.after[13]));
            let r = m.effect.tick_with(&ring, ep.ring_index, ep.frame_time, unset, fed);
            let d = m.effect.differs(&ep.after);
            if r.is_none() {
                prefused += 1;
            }
            if d.is_empty() {
                peq += 1;
            } else {
                pbad += 1;
                if pbad <= 10 {
                    println!("[mz] frame {}: the effect after its tick differs in words {d:?}", f.frame);
                }
            }
        }
        if verbose {
            println!("[mz] walk {k} frame {} dt {:e}: {} lines", f.frame, f.dt, f.lines.len());
        }
    }
    let s = &m.stats;
    println!(
        "[mz] {ran} of {} walks agree; {} lines ({} in the walk's order), {} commands computed or fed; fed {:?}",
        rec.len().min(max),
        s.lines,
        s.in_order,
        s.computed,
        s.fed
    );
    let fed: usize = s.fed.values().sum();
    println!("[mz] computed {} (lines less fed), fed {fed}", s.computed - fed.min(s.computed));
    println!("[mz] the game's activations: {:?}", s.activated);
    println!("[mz] valves fed: {} names, {} sets", s.valves_fed.len(), s.valves_fed.values().sum::<usize>());
    if verbose {
        println!("[mz] valves fed by name: {:?}", s.valves_fed);
    }
    println!("[mz] pauses fed: {:?}", s.paused_fed);
    println!("[mz] sequences the game started: {:?}", s.seqs_fed);
    println!("[mz] instances: {iframes} frames, {ieq} nodes equal, {ibad} differ");
    println!(
        "[mz] particle sources: {} made, {} matched to the record's; settings words at each tick: {} equal, {} differ, {} not matched, {} spent sources reset as the record's {:?}",
        m.sources.len(),
        m.source_ptr.len(),
        m.source_check.0,
        m.source_check.1,
        m.source_check.2,
        m.source_check.3,
        m.source_diffs
    );
    println!("[mz] the post effect: {peq} ticks equal, {pbad} differ; {prefused} with the target unset (m_34 fed)");
}
