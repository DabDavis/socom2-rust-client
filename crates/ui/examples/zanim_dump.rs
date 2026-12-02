//! (lane snd7) An anim's sequences and commands as `ui::zanim::load` reads them (game data: print, never commit the
//! output): `zanim_dump ZAR ANIM [ZDB]` (e.g. `/run/sp/m51/mzanim.zar outside_noise /run/sp/m51.zdb`).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut files = gamez::files::Files::new(oracle::disc().expect("SOCOM_ISO"));
    // ZDB (a third argument): the package mounted first (e.g. /run/sp/m51.zdb)
    if let Some(z) = a.get(3) {
        files.mount(Some(z)).expect("the package");
    }
    let sets = ui::zanim::load(&mut files, &a[1]).expect("the archive");
    for s in &sets {
        for an in &s.anims {
            let Some(n) = s.anim_name(an) else { continue };
            // "@NAME": the anims whose CALL_ANIMATION (45) names NAME
            if let Some(t) = a[2].strip_prefix('@') {
                for q in &an.seqs {
                    for c in q.cmds.iter().filter(|c| c.ty == 45 && c.data.len() > 7) {
                        if s.name(an, c.data[7] as usize).is_some_and(|x| x.eq_ignore_ascii_case(t.as_bytes())) {
                            println!("{:?} {:?} calls {t}", String::from_utf8_lossy(&s.name), String::from_utf8_lossy(n));
                        }
                    }
                }
                continue;
            }
            if a[2] == "-" {
                println!("{:?} {:?}", String::from_utf8_lossy(&s.name), String::from_utf8_lossy(n));
                continue;
            }
            if !n.eq_ignore_ascii_case(a[2].as_bytes()) {
                continue;
            }
            println!("set {:?} anim {:?} names {:?}", String::from_utf8_lossy(&s.name), String::from_utf8_lossy(n), s.names.iter().map(|x| String::from_utf8_lossy(x)).collect::<Vec<_>>());
            // (lane n26) the node refs: parent ref, name, search scope
            for (k, w) in an.node_refs.iter().enumerate() {
                let name = an.name_index.get((w >> 8 & 0x7FF) as usize).and_then(|&i| s.names.get(i as usize));
                println!(" node ref {k}: parent {} name {:?} search {}", w & 0xFF, name.map(|n| String::from_utf8_lossy(n)), w >> 19 & 7);
            }
            for (k, q) in an.seqs.iter().enumerate() {
                println!(" seq {k} flags {:#x}", q.flags);
                for c in &q.cmds {
                    println!("  {:3} {:<24} {:02x?}", c.ty, ui::zanim::cmd_name(c.ty).unwrap_or("?"), &c.data[..c.data.len().min(40)]);
                }
            }
        }
    }
}
