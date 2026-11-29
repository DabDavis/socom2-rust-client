//! Lane pworld5: the record-free walk's command ids (`client::mzfree::REGISTERED`: the systems' AddCmd order from the
//! decomp) held to the names a record's `[fe] C` lines give each id it ran (rec24a, `MZ_IDS_REC`), and RIPPLE /
//! RIPPLE_NODE_GROUP done at once on every run the record traced (func_00263F90 / func_00263E20 return true on every
//! path: the walk computes them so). Negative control: the table one id off agrees nowhere.
use std::io::BufRead;

#[test]
fn mzfree_ids() {
    let home = std::env::var("HOME").unwrap_or_default();
    let p = std::env::var("MZ_IDS_REC").unwrap_or(format!("{home}/.cache/socom-mstart/rec24a/run.log"));
    let Ok(f) = gamez::runlog::open(&p) else {
        if std::env::var("SIM_ALLOW_SKIP").as_deref() == Ok("1") {
            println!("SKIP: no {p}");
            return;
        }
        panic!("mzfree_ids: no {p} (SIM_ALLOW_SKIP=1 to skip)");
    };
    let mut names: std::collections::BTreeMap<u16, std::collections::BTreeSet<String>> = Default::default();
    let (mut ripples, mut ripples_done) = (0usize, 0usize);
    for l in std::io::BufReader::with_capacity(1 << 20, f).split(b'\n') {
        let Ok(l) = l else { break };
        let Some(r) = l.strip_prefix(b"[fe] C ") else { continue };
        let w: Vec<&[u8]> = r.split(|&b| b == b' ').collect();
        if w.len() < 6 {
            continue;
        }
        let Ok(t) = u16::from_str_radix(&String::from_utf8_lossy(w[3]), 16) else {
            continue;
        };
        names.entry(t).or_default().insert(String::from_utf8_lossy(w[4]).into_owned());
        if t == 0x25 || t == 0x26 {
            ripples += 1;
            ripples_done += (w[5] == b"1") as usize;
        }
    }
    let (mut same, mut differ, mut neg) = (0, 0, 0);
    for (t, n) in client::mzfree::REGISTERED {
        if let Some(r) = names.get(&t) {
            if r.len() == 1 && r.contains(n) {
                same += 1;
            } else {
                differ += 1;
                println!("{t:#x}: ours {n}, the record's {r:?}");
            }
        }
        if let Some(r) = names.get(&(t + 1)) {
            neg += r.contains(n) as usize;
        }
    }
    println!("REGISTERED: {same} ids the record ran named alike, {differ} not; one id off: {neg} alike");
    println!("RIPPLE / RIPPLE_NODE_GROUP: {ripples_done} of {ripples} runs done at once");
    assert!(same >= 10 && differ == 0, "the ids");
    assert_eq!(neg, 0, "the one-off control should agree nowhere");
    assert!(ripples > 0 && ripples_done == ripples, "a ripple command not done at once");
}
