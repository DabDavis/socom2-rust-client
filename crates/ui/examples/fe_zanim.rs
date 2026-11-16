//! The menu's scripts against the port's recorded run: every UI command its trace printed
//! (`[zanim] <anim> UI <command>(<argument>)`, PLAT_ZANIM_TRACE=1) looked for among that anim's
//! UI commands as `ui::zanim` decodes RUN/UIZANIM.ZAR. Usage: fe_zanim REC_DIR
use ui::zanim;
fn main() {
    let dir = std::env::args().nth(1).expect("the recording's directory");
    let disc = oracle::disc().expect("the disc");
    let mut files = gamez::files::Files::new(disc);
    let sets = zanim::load(&mut files, "RUN/UIZANIM.ZAR").expect("uizanim.zar");
    let (mut anims, mut seqs, mut cmds, mut ui) = (0, 0, 0, 0);
    let mut other = std::collections::BTreeMap::new();
    for s in &sets {
        for a in &s.anims {
            anims += 1;
            seqs += a.seqs.len();
            for q in &a.seqs {
                for c in &q.cmds {
                    cmds += 1;
                    if c.ty == zanim::UI_COMMAND {
                        ui += 1;
                    } else if zanim::cmd_name(c.ty).is_none() {
                        *other.entry(c.ty).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    println!(
        "{} sets, {anims} anims, {seqs} sequences, {cmds} commands ({ui} UI); types not core: {other:x?}",
        sets.len()
    );
    let log = std::fs::read(format!("{dir}/run.log")).unwrap_or_default();
    let (mut found, mut tried) = (0, 0);
    for l in String::from_utf8_lossy(&log).lines() {
        let Some(l) = l.strip_prefix("[zanim] ") else { continue };
        let Some((anim, rest)) = l.split_once(" UI ") else { continue };
        let Some((cmd, rest)) = rest.split_once('(') else { continue };
        let arg = rest.split(") ->").next().unwrap_or("");
        tried += 1;
        let hit = sets.iter().any(|s| {
            s.anims.iter().any(|a| {
                s.anim_name(a) == Some(anim.as_bytes())
                    && a.seqs
                        .iter()
                        .flat_map(|q| &q.cmds)
                        .flat_map(|c| c.ui().into_iter().chain(c.nested_ui()))
                        .any(|u| {
                            let n = s.name(a, u.command as usize);
                            (n == Some(cmd.as_bytes()) || (cmd == "?" && n.is_none()))
                                && s.name(a, u.argument as usize).unwrap_or(b"") == arg.as_bytes()
                        })
            })
        });
        if hit {
            found += 1;
        } else {
            println!("  not found: {anim} {cmd}({arg})");
        }
    }
    println!("the recorded run's UI commands: {found} of {tried} found in their anims");
}
