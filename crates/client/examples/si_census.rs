//! Every map's MZANIM SoftImage scripts (lane pworld9): `si_census` -- per set, each script's
//! params, data size and whether its frames tile the data exactly (16-byte header + 80 per track).
fn main() {
    let disc = oracle::disc().expect("disc");
    let games: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb"))
        .collect();
    for g in &games {
        let map = g.rsplit('/').next().unwrap().trim_end_matches(".zdb").to_string();
        let mut files = gamez::files::Files::new(oracle::disc().unwrap());
        if files.mount(Some(g)).is_none() {
            continue;
        }
        let sp = if map.starts_with("mp") { "mp" } else { "sp" };
        let path = format!("/run/{sp}/{map}/mzanim.zar");
        let Some(sets) = ui::zanim::load(&mut files, &path) else { continue };
        for s in &sets {
            for (i, sc) in s.si_scripts.iter().enumerate() {
                let mut at = 0usize;
                let mut frames = 0;
                let mut flags_seen = 0u32;
                let mut ok = true;
                while at + 16 <= sc.data.len() {
                    let f = u32::from_le_bytes(sc.data[at..at + 4].try_into().unwrap());
                    flags_seen |= f;
                    at += 16 + 80 * (f & 7).count_ones() as usize;
                    frames += 1;
                    if f & !7 != 0 {
                        ok = false;
                    }
                }
                println!(
                    "{map} set {} si {i}: params {:02x?} size {} data {} frames {frames} flags {flags_seen:#x} tiles {}",
                    String::from_utf8_lossy(&s.name),
                    sc.params,
                    sc.size,
                    sc.data.len(),
                    ok && at == sc.data.len()
                );
            }
        }
    }
}
