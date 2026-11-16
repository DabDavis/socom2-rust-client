//! The UI commands (verbs, with their arguments) each of RUN/UIZANIM.ZAR's sets calls, nested
//! conditions included. Usage: fe_verbs [SET_SUBSTRING ...] (none: the set names only)
use ui::zanim;
fn main() {
    let want: Vec<String> = std::env::args().skip(1).map(|s| s.to_ascii_lowercase()).collect();
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let sets = zanim::load(&mut files, "RUN/UIZANIM.ZAR").expect("uizanim.zar");
    // @NAME: the anims whose name table holds NAME (who calls or names it)
    if let Some(w) = want.first().and_then(|w| w.strip_prefix('@')) {
        for s in &sets {
            for a in &s.anims {
                if (0..a.name_index.len()).any(|i| s.name(a, i).is_some_and(|n| n.eq_ignore_ascii_case(w.as_bytes()))) {
                    println!("{} / {}", String::from_utf8_lossy(&s.name), String::from_utf8_lossy(s.anim_name(a).unwrap_or(b"?")));
                }
            }
        }
        return;
    }
    for s in &sets {
        let name = String::from_utf8_lossy(&s.name).to_string();
        if want.is_empty() {
            println!("{name} ({} anims)", s.anims.len());
            continue;
        }
        if !want.iter().any(|w| name.to_ascii_lowercase().contains(w)) {
            continue;
        }
        let mut verbs = std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
        for a in &s.anims {
            for q in &a.seqs {
                for c in &q.cmds {
                    for u in c.ui().into_iter().chain(c.nested_ui()) {
                        let v = String::from_utf8_lossy(s.name(a, u.command as usize).unwrap_or(b"?")).to_string();
                        let g = String::from_utf8_lossy(s.name(a, u.argument as usize).unwrap_or(b"")).to_string();
                        verbs.entry(v).or_default().insert(g);
                    }
                }
            }
        }
        println!("== {name}");
        for (v, g) in verbs {
            let g: Vec<_> = g.into_iter().take(6).collect();
            println!("  {v}  {g:?}");
        }
    }
}
