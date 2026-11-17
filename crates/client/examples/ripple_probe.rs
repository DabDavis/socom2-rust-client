//! The M51 MZANIM's RIPPLE and RIPPLE_NODE_GROUP records (lane M7).
fn main() {
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .unwrap();
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).unwrap();
    for e in &files.package().unwrap().entries {
        let n = String::from_utf8_lossy(&e.name);
        if n.to_ascii_lowercase().contains("zanim") {
            println!("entry {n}");
        }
    }
    let path = std::env::args().nth(1).unwrap_or("/run/sp/m51/mzanim.zar".into());
    let sets = ui::zanim::load(&mut files, &path).expect("zanim");
    for s in &sets {
        for a in &s.anims {
            let an = s.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
            for (k, q) in a.seqs.iter().enumerate() {
                for c in &q.cmds {
                    if c.ty == 0x25 || c.ty == 0x26 {
                        let hex: Vec<String> = c
                            .data
                            .chunks(4)
                            .map(|w| format!("{:08x}", u32::from_le_bytes(w.try_into().unwrap_or([0; 4]))))
                            .collect();
                        println!("{an} seq {k} ty {:x}: {}", c.ty, hex.join(" "));
                        let names: Vec<String> = (0..a.name_index.len())
                            .map(|i| s.name(a, i).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default())
                            .collect();
                        println!("   names {:?} node_refs {:x?}", names, a.node_refs);
                    }
                }
            }
        }
    }
}
