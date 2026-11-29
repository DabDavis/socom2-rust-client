//! (lane vu1pipe) VU1's cost per recorded field, native against the interpreter, on the game's own launches:
//! EVERY recorded launch of a recording (`PLAT_VU1_RECORD`) from its recorded start through [`Vu1::run`] with
//! the native gate on (`native`: a launch whose list names a handler not native yet falls back to the
//! interpreter, as in the product) or off (`interp`), or only the start copied (`none`, the harness's own cost
//! to subtract). (lane vu1final) `product`: the product build's path ([`vu::native::run_native`]: no list
//! pre-scan, no 16 KB start copy -- the oracle gate's `native` keeps both for its interpreter rerun). Outside the measured loop every launch is checked against the recording (end pc, registers,
//! memory, kicks), so a fast wrong engine cannot report a cost.
//!
//! ```text
//! frame_bench native|product|interp|none [FILE.vu1rec [N]]   (default ~/.cache/socom-vu/b-mission.vu1rec, its first
//!                                                    N launches: default 10,000)
//! valgrind --tool=callgrind --toggle-collect='*frame_bench*launches*' target/release/examples/frame_bench native
//! ```
//!
//! Prints the launches, the recording's fields and the gate's counts; instructions per field are the
//! callgrind total over the fields. Game-derived input, printed output only.

use vu::rec::{Reader, Record};
use vu::{GifPacket, Vu1, VuState};

struct Start {
    pc: u32,
    st: VuState,
    mem: Vec<u32>,
}

/// The measured loop.
#[inline(never)]
fn launches(vu: &mut Vu1, starts: &[Start], mode: &str) -> u64 {
    let mut s = 0u64;
    for l in starts {
        vu.state = l.st;
        vu.mem.copy_from_slice(&l.mem);
        if mode == "product" {
            s += vu::native::run_native(vu, l.pc).unwrap().kicks.len() as u64;
        } else if mode != "none" {
            s += vu.run(l.pc).unwrap().kicks.len() as u64;
        }
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_else(|| "native".into());
    let file = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| format!("{}/.cache/socom-vu/b-mission.vu1rec", std::env::var("HOME").unwrap()));
    let limit: usize = args.get(3).and_then(|n| n.parse().ok()).unwrap_or(10_000);
    let bytes = std::fs::read(&file).unwrap();
    let mut vu = Vu1::new();
    let mut shadow = vec![0u32; 4096];
    let mut starts = Vec::new();
    let mut fields = std::collections::BTreeSet::new();
    let mut wants = Vec::new();
    for r in Reader::new(&bytes).unwrap() {
        match r.unwrap() {
            Record::Snap(s) => {
                shadow = s.mem.clone();
                vu.micro.copy_from_slice(&s.micro);
                vu.code_changed();
            }
            Record::Micro(m) => {
                vu.micro.copy_from_slice(&m);
                vu.code_changed();
            }
            Record::Launch(_) if starts.len() >= limit => break,
            Record::Launch(l) => {
                vu::rec::apply(&mut shadow, &l.mem_before);
                starts.push(Start {
                    pc: l.pc & 2047,
                    st: l.before,
                    mem: shadow.clone(),
                });
                fields.insert(l.field);
                vu::rec::apply(&mut shadow, &l.mem_after);
                let kicks: Vec<GifPacket> = l
                    .kicks
                    .iter()
                    .map(|(q, w)| GifPacket {
                        qw: *q,
                        data: w.chunks(4).map(|c| c.try_into().unwrap()).collect(),
                    })
                    .collect();
                wants.push((l.end_pc, l.after, shadow.clone(), kicks));
            }
            _ => {}
        }
    }
    vu.set_micro_trusted(true);
    vu.set_native(mode == "native" || mode == "product");
    // the check, outside the measured loop
    if std::env::var_os("FRAME_BENCH_NOCHECK").is_none() && mode != "none" {
        for (l, (end, after, mem, kicks)) in starts.iter().zip(&wants) {
            vu.state = l.st;
            vu.mem.copy_from_slice(&l.mem);
            let r = if mode == "product" {
                vu::native::run_native(&mut vu, l.pc).unwrap()
            } else {
                vu.run(l.pc).unwrap()
            };
            assert!(
                r.end_pc == *end && vu.state == *after && vu.mem == *mem && r.kicks == *kicks,
                "a launch differs from the recording"
            );
        }
        println!("{mode}: {} launches equal to the recording", starts.len());
        vu.set_native(mode == "native" || mode == "product");
    }
    let t0 = std::time::Instant::now();
    let mut s = 0;
    let passes = 5;
    for _ in 0..passes {
        s = launches(&mut vu, &starts, &mode);
    }
    let ms = t0.elapsed().as_secs_f64() * 1e3 / passes as f64 / fields.len() as f64;
    println!("{mode}: {ms:.2} ms a field (wall clock, {passes} passes)");
    println!(
        "{mode}: {} launches over {} fields ({s} kicks); gate {:?}",
        starts.len(),
        fields.len(),
        vu.native_stats()
    );
}
