//! The AI map's cell centres (lane S7, `sim::aimap`) held to the port's `[ai]` records: every
//! controller line whose path has points carries `m_leg_to` = the centre of the path's last point
//! (func_0056C080: `GetCellCenter(path.back())`, y zeroed), set when the leg was. SOCOM_AI_RECS as
//! ai_record.rs.
use sim::{ai, aimap};

#[test]
fn leg_to_is_the_last_points_centre() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs =
        std::env::var("SOCOM_AI_RECS").unwrap_or_else(|_| ["walkc1", "walkc2"].map(|r| format!("{home}/.cache/socom-ai/{r}")).join(":"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    if let Ok(o) = std::env::var("AIMAP_DUMP") {
        std::fs::write(o, files.open("/run/sp/m51/aimaps.mps").expect("aimaps.mps")).unwrap();
    }
    let maps = aimap::AiMaps::load(&mut files, "m51", &ovl.zsealetc).expect("aimaps.mps");
    let m = &maps.first;
    println!(
        "m51: {} maps; the first v{} {:?} {}x{} cells {} pitch {} {} actions {} offset {}",
        maps.count,
        m.version,
        m.name,
        m.nx,
        m.ny,
        m.cells.len(),
        m.dx,
        m.dy,
        m.actions.len(),
        maps.action_offset
    );
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let rec = ai::parse(&String::from_utf8_lossy(&log));
        let (mut same, mut diff, mut acted, mut ctl, mut held, mut froms) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        for f in &rec.frames {
            for (id, s) in &f.seals {
                let (Some(p), Some(g)) = (&s.p, &s.g) else { continue };
                // a leg set during this PreTick (func_0056C080 with points): the g line's leg differs
                if g.leg_to == p.leg_to && g.leg_from == p.leg_from {
                    held += 1;
                    continue;
                }
                let Some(&(w, _, _)) = g.path_tail.first() else { continue };
                if g.leg_len.unwrap_or(0.0) == 0.0 && g.leg_to == [0.0; 3] {
                    continue;
                }
                let l = aimap::Loc::from_word(w);
                let c = maps.cell_center(l).unwrap_or([f32::NAN; 3]);
                let want = [g.leg_to[0].to_bits(), g.leg_to[2].to_bits()];
                // the leg's start: the point popped (RouteLegBack: p's last point), else the SEAL's cell
                let from = match p.path_tail.first() {
                    Some(&(pw, _, _)) if pw != w => maps.cell_center(aimap::Loc::from_word(pw)),
                    _ => maps.cell_center(aimap::Loc::from_word(p.here)),
                }
                .unwrap_or([f32::NAN; 3]);
                let dx = c[0] - from[0];
                let dz = c[2] - from[2];
                let len = (dx * dx + dz * dz).sqrt();
                let from_ok = [from[0].to_bits(), from[2].to_bits()] == [g.leg_from[0].to_bits(), g.leg_from[2].to_bits()];
                if !from_ok || g.leg_len.is_some_and(|l| l.to_bits() != len.to_bits()) {
                    froms += 1;
                    println!(
                        "{dir} f{} seal {id}: leg from {:?} len {:?}, this side {from:?} {len}",
                        f.n, g.leg_from, g.leg_len
                    );
                }
                if [c[0].to_bits(), c[2].to_bits()] == want {
                    same += 1;
                    if m.cell(l).is_some_and(|c| c & 0x80 != 0) {
                        acted += 1;
                    }
                } else {
                    diff += 1;
                    if diff <= 8 {
                        println!(
                            "{dir} f{} seal {id}: {l:?} centre {c:?}, leg {:?} -> {:?} (p {:?} -> {:?}) path {} {:?}",
                            f.n, g.leg_from, g.leg_to, p.leg_from, p.leg_to, g.path_len, g.path_tail
                        );
                    }
                }
                // negative control: the centre without the half cell
                let n0 = m.min[0] + l.x as f32 * m.dx;
                if n0.to_bits() == want[0] {
                    ctl += 1;
                }
            }
        }
        println!(
            "{dir}: legs set {} -- leg_to = centre(path.back()) {same}, differ {diff} ({acted} on action cells); held {held}; leg_from/leg_len differ {froms}; negative control (no half cell) {ctl}",
            same + diff
        );
        assert!(same > 0);
        assert_eq!(diff, 0, "{dir}: the leg's end");
        assert_eq!(ctl, 0);
        assert_eq!(froms, 0, "{dir}: the leg's start and length");
    }
}
