//! The M51 MZANIM's anims, command by command (lane M9): `mzanim_dump [ANIM ...]` (none: every
//! anim's name and its sequences' verbs).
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
    let path = std::env::var("ZAR").unwrap_or("/run/sp/m51/mzanim.zar".into());
    let want: Vec<String> = std::env::args().skip(1).collect();
    let sets = ui::zanim::load(&mut files, &path).expect("zanim");
    for s in &sets {
        println!("set {} ({} anims)", String::from_utf8_lossy(&s.name), s.anims.len());
        for a in &s.anims {
            let an = s.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
            if !want.is_empty() && !want.contains(&an) {
                if want.is_empty() {
                    println!("  {an}");
                }
                continue;
            }
            let names: Vec<String> = (0..a.name_index.len())
                .map(|i| s.name(a, i).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default())
                .collect();
            println!("anim {an}: params {:02x?} names {:?} node_refs {:x?}", a.params, names, a.node_refs);
            for (k, q) in a.seqs.iter().enumerate() {
                println!("  seq {k} name {} flags {:x}", q.name_index, q.flags);
                let mut pc = 28;
                for c in &q.cmds {
                    let hex: Vec<String> = c
                        .data
                        .chunks(4)
                        .map(|w| {
                            let mut b = [0u8; 4];
                            b[..w.len()].copy_from_slice(w);
                            format!("{:08x}", u32::from_le_bytes(b))
                        })
                        .collect();
                    let n = ui::zanim::cmd_name(c.ty).map(str::to_string).unwrap_or(format!("{:#x}", c.ty));
                    println!("    {pc:4} {n} {}", hex.join(" "));
                    pc += c.data.len();
                }
            }
        }
    }
}
