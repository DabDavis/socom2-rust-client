//! (lane vu1clip) The per-handler hold: every recorded VU1 launch (`PLAT_VU1_RECORD`, the port itself) whose
//! command list names a command with a native handler is run on the interpreter pair by pair from its
//! recorded start, and every native handler it dispatched is run from the interpreter's machine at the
//! handler's entry and held to the interpreter's at its exit -- registers, data memory, kicks, where it left
//! and the pairs it ran ([`vu::native::check_handlers`]). Whole launches go native only when every handler in
//! their list is native; this holds each handler on the game's own data before that.
//!
//! Recordings: `$SOCOM_VU_RECORD` (a file or a directory of `*.vu1rec`), default `$HOME/.cache/socom-vu/`;
//! without any the test says SKIP and passes. `VU_HANDLERS_MAX=N` stops after N launches checked per file.
//! `cargo test --release -p vu --test native_handlers -- --nocapture` for the counts.

use std::path::PathBuf;
use vu::Vu1;
use vu::native::{self, HandlerTally};
use vu::rec::{self, Reader, Record};

fn recordings() -> Vec<PathBuf> {
    let p = std::env::var_os("SOCOM_VU_RECORD")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/socom-vu")));
    let Some(p) = p else { return vec![] };
    if p.is_file() {
        return vec![p];
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "vu1rec"))
        .collect();
    v.sort();
    v
}

#[test]
fn recorded_handlers_run_natively_as_interpreted() {
    let files = recordings();
    if files.is_empty() {
        println!("SKIP: no VU1 recordings (SOCOM_VU_RECORD or ~/.cache/socom-vu)");
        return;
    }
    let max: u64 = std::env::var("VU_HANDLERS_MAX")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(u64::MAX);
    let mut all = HandlerTally::default();
    for f in &files {
        let bytes = std::fs::read(f).expect("read recording");
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let mut vu = Vu1::new();
        let mut shadow = vec![0u32; 4096];
        let mut t = HandlerTally::default();
        let mut matched = 0u64;
        for r in Reader::new(&bytes).expect("header") {
            match r.expect("record") {
                Record::Snap(s) => {
                    shadow = s.mem.clone();
                    vu.micro.copy_from_slice(&s.micro);
                    vu.code_changed();
                }
                Record::Micro(m) => {
                    vu.micro.copy_from_slice(&m);
                    vu.code_changed();
                }
                Record::Launch(l) => {
                    rec::apply(&mut shadow, &l.mem_before);
                    // (lane vu1rest) and every launch at 1656: the skinned mesh's continuation is native
                    let pc = l.pc & 2047;
                    if (pc == 873 && native::vu1::names_native(&shadow) || pc == native::vu1::SKIN)
                        && t.launches < max
                        && native::image(&vu.micro) == Ok(native::Image::Vu1R0001)
                    {
                        vu.state = l.before;
                        vu.mem.copy_from_slice(&shadow);
                        let r = native::check_handlers(&mut vu, pc, &mut t).expect("the launch");
                        assert_eq!(
                            vu.state, l.after,
                            "{name}: launch {}: the stepped run differs from the recording",
                            l.index
                        );
                        assert_eq!(r.end_pc, l.end_pc);
                        matched += 1;
                    }
                    rec::apply(&mut shadow, &l.mem_after);
                }
                _ => {}
            }
        }
        println!("{name}: {} (stepped runs equal to the recording: {matched})", t.summary());
        for (k, n) in t.equal {
            *all.equal.entry(k).or_default() += n;
        }
        for (k, n) in t.to_tail {
            *all.to_tail.entry(k).or_default() += n;
        }
        for (k, n) in t.wrong_by {
            *all.wrong_by.entry(k).or_default() += n;
        }
        for (k, n) in t.unproven {
            *all.unproven.entry(k).or_default() += n;
        }
        all.launches += t.launches;
        all.first.extend(t.first);
    }
    println!("all: {}", all.summary());
    for f in &all.first {
        println!("  WRONG {f}");
    }
    assert_eq!(all.wrong(), 0, "native handlers differ from the interpreter");
}
