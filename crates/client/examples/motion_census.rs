//! Lane M16: OBJECT_MOTION's flags disc-wide -- every .zar of every package that loads as ZAnim
//! sets (the maps' mzanim.zar, run/czanim.zar, the UI's), each OBJECT_MOTION command's flag word (`motion_census`; FLAG=0x20000 lists the commands with it).
fn main() {
    let disc = oracle::disc().expect("disc");
    let want: u32 = std::env::var("FLAG")
        .ok()
        .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0x20000);
    let zdbs: Vec<String> = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .filter(|p| p.ends_with(".zdb"))
        .collect();
    let mut by_flag = std::collections::BTreeMap::<u32, usize>::new();
    let mut seen = std::collections::HashSet::new();
    let (mut loaded, mut cmds) = (0usize, 0usize);
    let mut files = gamez::files::Files::new(disc);
    for z in &zdbs {
        let Some(pk) = files.mount(Some(z)) else { continue };
        let names: Vec<String> = pk
            .entries
            .iter()
            .map(|e| String::from_utf8_lossy(&e.name).to_ascii_lowercase())
            .filter(|n| n.ends_with(".zar"))
            .collect();
        for path in names {
            if !seen.insert(path.clone()) {
                continue;
            }
            let Some(sets) = ui::zanim::load(&mut files, &path) else {
                if path.contains("zanim") {
                    println!("{path}: not loaded");
                }
                continue;
            };
            loaded += 1;
            for s in &sets {
                for a in &s.anims {
                    let an = s.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
                    for (k, q) in a.seqs.iter().enumerate() {
                        for c in &q.cmds {
                            if c.ty != ui::exec::ty::OBJECT_MOTION || c.data.len() < 8 {
                                continue;
                            }
                            cmds += 1;
                            let f = u32::from_le_bytes(c.data[4..8].try_into().unwrap());
                            *by_flag.entry(f).or_default() += 1;
                            if f & want != 0 {
                                println!("{path} {an} seq {k}: flags {f:#x}");
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "{} archives, {loaded} loaded as ZAnim sets; {cmds} OBJECT_MOTION commands by flags: {by_flag:x?}",
        seen.len()
    );
}
