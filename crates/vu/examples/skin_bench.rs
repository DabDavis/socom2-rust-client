//! (lane vu1rest) The skinned mesh's cost, native against the interpreter, on the game's own data: every
//! recorded launch at 1656 (the continuation: another bone, or the last bone's UVs then tag 102) and every
//! recorded launch at 873 stepped to tag 82's jump-table entry (966: one bone, ending at 1655). The list after
//! the continuation is cut to tag 102 (when it is next) and the end command, so a run is the skinned mesh
//! alone. Each start is run both ways once and compared (registers, memory, kicks, end pc), then the timed
//! loop runs one engine. Count instructions with callgrind (deterministic; this box's wall clock is shared):
//!
//! ```text
//! skin_bench native|interp|none [FILE.vu1rec ...]   (default ~/.cache/socom-vu/*.vu1rec)
//! SKIN_BENCH_NOCHECK=1 valgrind --tool=callgrind --toggle-collect='*skin_bench*launches*' \
//!     target/release/examples/skin_bench native
//! ```
//!
//! Recordings are game-derived: read at run time, nothing printed but counts.

use vu::native::vu1::{self, Next};
use vu::{GifPacket, Snaps, Vu1, VuState};

/// A start: the pc (1656, or 966: tag 82's entry), the machine.
type Start = (u32, VuState, Vec<u32>);

fn native_run(pc: u32, st: &mut VuState, mem: &mut [u32; 4096], kicks: &mut Vec<GifPacket>) -> u32 {
    if pc == vu1::SKIN {
        let end = vu1::launch(st, mem, pc, kicks).expect("not refused");
        st.tpc = end;
        return end;
    }
    match vu1::run_handler(pc, st, mem, kicks)
        .expect("a native handler")
        .0
        .expect("not refused")
    {
        Next::End(e) => e,
        Next::Loop => unreachable!("tag 82 ends the launch"),
    }
}

/// The timed loop.
#[inline(never)]
fn launches(vu: &mut Vu1, starts: &[Start], mode: &str) -> u64 {
    let mut s = 0u64;
    for (pc, st, mem) in starts {
        match mode {
            "interp" => {
                vu.state = *st;
                vu.mem.copy_from_slice(mem);
                s += vu.run_interp(*pc).unwrap().end_pc as u64;
            }
            "native" => {
                let (mut st, mut kicks) = (*st, Vec::new());
                vu.mem.copy_from_slice(mem);
                let m: &mut [u32; 4096] = vu.mem.as_mut_slice().try_into().unwrap();
                s += native_run(*pc, &mut st, m, &mut kicks) as u64;
            }
            _ => {
                vu.state = *st;
                vu.mem.copy_from_slice(mem);
            }
        }
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_else(|| "native".into());
    let mut files: Vec<std::path::PathBuf> = args[2.min(args.len())..].iter().map(Into::into).collect();
    if files.is_empty() {
        let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".cache/socom-vu");
        files = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "vu1rec"))
            .collect();
        files.sort();
    }
    let mut vu = Vu1::new();
    let mut starts: Vec<Start> = Vec::new();
    let q = |i: u32| ((340 + i as usize) & 1023) * 4;
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        let mut shadow = vec![0u32; 4096];
        for r in vu::rec::Reader::new(&bytes).unwrap() {
            match r.unwrap() {
                vu::rec::Record::Snap(s) => {
                    shadow = s.mem.clone();
                    vu.micro.copy_from_slice(&s.micro);
                    vu.code_changed();
                }
                vu::rec::Record::Micro(m) => {
                    vu.micro.copy_from_slice(&m);
                    vu.code_changed();
                }
                vu::rec::Record::Launch(l) => {
                    vu::rec::apply(&mut shadow, &l.mem_before);
                    let ok = vu::native::image(&vu.micro) == Ok(vu::native::Image::Vu1R0001);
                    let pc = l.pc & 2047;
                    if ok && pc == vu1::SKIN {
                        let mut mem = shadow.clone();
                        // after the last bone: tag 102 if it is next, then the end command
                        let k = l.before.vi[14];
                        let k = if mem[q(k)] & 0xFFFF == 102 { k + 1 } else { k };
                        mem[q(k)] = 66;
                        starts.push((pc, l.before, mem));
                    } else if ok && pc == 873 {
                        vu.state = l.before;
                        vu.mem.copy_from_slice(&shadow);
                        vu.snaps = Some(Snaps::at(&[966]));
                        vu.step_limit = 200_000;
                        let _ = vu.run_interp(873);
                        if let Some(e) = vu.snaps.take().unwrap().taken.into_iter().next() {
                            starts.push((966, e.state, e.mem));
                        }
                    }
                    vu::rec::apply(&mut shadow, &l.mem_after);
                }
                _ => {}
            }
        }
    }
    vu.step_limit = vu::core::MAX_STEPS;
    vu.set_micro_trusted(true);
    if std::env::var_os("SKIN_BENCH_NOCHECK").is_none() {
        let mut pairs = 0u64;
        let (a, b) = (
            starts.iter().filter(|s| s.0 == 966).count(),
            starts.iter().filter(|s| s.0 != 966).count(),
        );
        for (pc, st, mem) in &starts {
            vu.state = *st;
            vu.mem.copy_from_slice(mem);
            let want = vu.run_interp(*pc).unwrap();
            pairs += want.steps as u64;
            let (mut s2, mut m2, mut k2) = (*st, mem.clone(), Vec::new());
            let m: &mut [u32; 4096] = m2.as_mut_slice().try_into().unwrap();
            let end = native_run(*pc, &mut s2, m, &mut k2);
            s2.tpc = end;
            assert!(
                end == want.end_pc && s2 == vu.state && m2 == vu.mem && k2 == want.kicks,
                "a start differs (pc {pc})"
            );
        }
        println!(
            "{} starts ({a} at tag 82, {b} continuations at 1656): {pairs} pairs interpreted; native equal on every one",
            starts.len()
        );
    }
    let s = launches(&mut vu, &starts, &mode);
    println!("{mode}: {s}");
}
