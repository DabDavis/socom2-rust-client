//! (lane vu1clip) The clip path's cost, native against the interpreter, on the game's own data: every recorded
//! launch that dispatches tag 2 is stepped to the handler's jump-table entry (886) and its machine taken there
//! ([`vu::Vu1::snaps`]); the list is then cut to the clip path alone -- the command after tag 2 made tag 76
//! and the one after that the end command, the reset words pointing at the 76 -- so a run from 886 clips
//! every triangle of the batch and nothing else. Each start is run both ways once and compared (registers,
//! memory, kicks), then the timed loop runs one engine. Count instructions with callgrind (deterministic;
//! this box's wall clock is shared):
//!
//! ```text
//! clip_bench native|interp|none [FILE.vu1rec ...]   (default ~/.cache/socom-vu/*.vu1rec)
//! CLIP_BENCH_NOCHECK=1 valgrind --tool=callgrind --toggle-collect='*clip_bench*launches*' \
//!     target/release/examples/clip_bench native
//! ```
//!
//! Recordings are game-derived: read at run time, nothing printed but counts.

use vu::native::vu1::{self, Next};
use vu::{GifPacket, Snaps, Vu1, VuState};

/// From the machine at a jump-table entry: the native handlers dispatched as 876-883 dispatch them, to the
/// launch's end (the dispatch's register writes as `vu::native::vu1::launch` makes them).
fn native_from(target: u32, st: &mut VuState, mem: &mut [u32; 4096], kicks: &mut Vec<GifPacket>) -> u32 {
    let mut t = target;
    loop {
        match vu1::run_handler(t, st, mem, kicks)
            .expect("a native handler")
            .0
            .expect("not refused")
        {
            Next::End(pc) => return pc,
            Next::Loop => {
                let q = ((st.vi[14] as u16 as i16 as i32 + 340) & 1023) as usize;
                let tag = mem[q * 4] & 0xFFFF;
                st.vi[5] = tag;
                st.vi[4] = 884;
                st.vi[14] = (st.vi[14] + 1) & 0xFFFF;
                st.vi[3] = (tag + 884) & 0xFFFF;
                t = ((tag + 884) & 0xFFFF) & 2047;
            }
        }
    }
}

/// The timed loop.
#[inline(never)]
fn launches(vu: &mut Vu1, starts: &[(VuState, Vec<u32>)], mode: &str) -> u64 {
    let mut s = 0u64;
    for (st, mem) in starts {
        match mode {
            "interp" => {
                vu.state = *st;
                vu.mem.copy_from_slice(mem);
                s += vu.run_interp(886).unwrap().kicks.len() as u64;
            }
            "native" => {
                let (mut st, mut kicks) = (*st, Vec::new());
                vu.mem.copy_from_slice(mem);
                let m: &mut [u32; 4096] = vu.mem.as_mut_slice().try_into().unwrap();
                s += native_from(886, &mut st, m, &mut kicks) as u64 + kicks.len() as u64;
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
    let mut starts = Vec::new();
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
                    if l.pc & 2047 == 873 && vu::native::image(&vu.micro) == Ok(vu::native::Image::Vu1R0001) && vu1::names_native(&shadow) {
                        vu.state = l.before;
                        vu.mem.copy_from_slice(&shadow);
                        vu.snaps = Some(Snaps::at(&[886]));
                        let _ = vu.run_interp(873);
                        if let Some(e) = vu.snaps.take().unwrap().taken.into_iter().next() {
                            let mut mem = e.mem;
                            // the list from tag 2 on: 76, then the end command; the reset words at the 76
                            let k = (e.state.vi[14] as usize) & 1023; // the command after tag 2
                            let q = |i: usize| ((340 + i) & 1023) * 4;
                            mem[q(k)] = 76;
                            mem[q(k) + 1] = k as u32;
                            mem[q(k + 1)] = 66;
                            mem[q(k + 1) + 1] = k as u32;
                            starts.push((e.state, mem));
                        }
                    }
                    vu::rec::apply(&mut shadow, &l.mem_after);
                }
                _ => {}
            }
        }
    }
    vu.set_micro_trusted(true);
    let (mut pairs, mut tris) = (0u64, 0u64);
    if std::env::var_os("CLIP_BENCH_NOCHECK").is_none() {
        for (st, mem) in &starts {
            vu.state = *st;
            vu.mem.copy_from_slice(mem);
            let want = vu.run_interp(886).unwrap();
            pairs += want.steps as u64;
            tris += mem[((st.vi[1] as usize + 2) & 1023) * 4 + 3] as u64 & 0xFFFF;
            let (mut s2, mut m2, mut k2) = (*st, mem.clone(), Vec::new());
            let m: &mut [u32; 4096] = m2.as_mut_slice().try_into().unwrap();
            let end = native_from(886, &mut s2, m, &mut k2);
            s2.tpc = end;
            assert!(
                end == want.end_pc && s2 == vu.state && m2 == vu.mem && k2 == want.kicks,
                "a start differs"
            );
        }
        println!(
            "{} starts (recorded tag-2 batches, the clip path alone): {tris} triangles, {pairs} pairs interpreted; native equal on every one",
            starts.len()
        );
    }
    let s = launches(&mut vu, &starts, &mode);
    println!("{mode}: {s}");
}
