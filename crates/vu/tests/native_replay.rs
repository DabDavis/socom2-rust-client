//! (lane vu1native) Every recorded VU1 launch (`PLAT_VU1_RECORD`, the port itself: the primary hold) offered
//! to the native code from its recorded start: each launch [`vu::native::covers`] takes is run natively and
//! compared with the recording -- every register, data memory, the end pc and every kick; each launch it
//! refuses is counted by reason (the interpreter runs those, held by `tests/replay.rs`). Native launches
//! must also never refuse mid-way here (a recorded list is one the game made).
//!
//! The recordings are game-derived and never in a repository: `$SOCOM_VU_RECORD` (a file or a directory of
//! `*.vu1rec`), default `$HOME/.cache/socom-vu/`; without any the test says SKIP and passes.
//! `cargo test --release -p vu --test native_replay -- --nocapture` for the counts.

use std::collections::BTreeMap;
use std::path::PathBuf;
use vu::GifPacket;
use vu::native::{self, Refusal};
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
fn recorded_launches_run_natively_as_recorded() {
    let files = recordings();
    if files.is_empty() {
        println!("SKIP: no VU1 recordings (SOCOM_VU_RECORD or ~/.cache/socom-vu)");
        return;
    }
    let (mut launches, mut native_n, mut wrong) = (0u64, 0u64, 0u64);
    let mut refused: BTreeMap<String, u64> = BTreeMap::new();
    let mut first = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).expect("read recording");
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let mut shadow = vec![0u32; 4096];
        let mut img: Result<native::Image, Refusal> = Err(Refusal::Image(0));
        for r in Reader::new(&bytes).expect("header") {
            match r.expect("record") {
                Record::Snap(s) => {
                    shadow = s.mem.clone();
                    img = native::image(&s.micro);
                }
                Record::Micro(m) => img = native::image(&m),
                Record::Launch(l) => {
                    launches += 1;
                    rec::apply(&mut shadow, &l.mem_before);
                    let pc = l.pc & 2047;
                    let gate = img.and_then(|i| native::covers(i, &l.before, &shadow, pc).map(|_| i));
                    match gate {
                        Err(why) => {
                            let k = match why {
                                Refusal::Entry { pc } => format!("entry pc {pc}"),
                                Refusal::Handler { target } => format!("handler {target} (tag {})", target as i32 - 884),
                                w => format!("{w:?}"),
                            };
                            *refused.entry(k).or_default() += 1;
                            rec::apply(&mut shadow, &l.mem_after);
                        }
                        Ok(i) => {
                            native_n += 1;
                            let (mut st, mut mem, mut kicks) = (l.before, shadow.clone(), Vec::<GifPacket>::new());
                            let end = native::launch(i, &mut st, &mut mem, pc, &mut kicks);
                            rec::apply(&mut shadow, &l.mem_after);
                            let want_kicks: Vec<GifPacket> = l
                                .kicks
                                .iter()
                                .map(|(q, w)| GifPacket {
                                    qw: *q,
                                    data: w.chunks(4).map(|c| c.try_into().unwrap()).collect(),
                                })
                                .collect();
                            let bad = match end {
                                Err(why) => Some(format!("refused mid-launch: {why:?}")),
                                Ok(e) if e != l.end_pc => Some(format!("end pc {e} (recorded {})", l.end_pc)),
                                Ok(_) if st != l.after => Some(format!("registers: {}", native::reg_diff(&l.after, &st))),
                                Ok(_) if mem != shadow => Some("data memory".into()),
                                Ok(_) if kicks != want_kicks => Some(format!("kicks: {} (recorded {})", kicks.len(), want_kicks.len())),
                                Ok(_) => None,
                            };
                            if let Some(b) = bad {
                                wrong += 1;
                                if first.len() < 8 {
                                    first.push(format!("{name}: launch {} pc {pc}: {b}", l.index));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    println!("native replay: {launches} recorded launches, {native_n} run natively, {wrong} wrong");
    for (k, n) in &refused {
        println!("  refused (interpreter): {k}: {n}");
    }
    for l in &first {
        println!("  WRONG {l}");
    }
    assert_eq!(wrong, 0, "native launches differ from the recording");
}

/// (lane vu1final) The product's launch path ([`native::run_native`], what `Vu1::run` is without the `oracle`
/// feature, where a refusal panics) refuses an image it was not written for before touching anything: the
/// refusal and no start registers (the launch never began), the registers and memory as they were.
#[test]
fn product_path_refuses_an_unknown_image_untouched() {
    let mut vu = vu::Vu1::new();
    vu.micro[0] = 0x1234_5678;
    vu.mem[7] = 42;
    let st0 = vu.state;
    match native::run_native(&mut vu, 873) {
        Err((Refusal::Image(h), None)) => assert_eq!(h, native::micro_hash(&vu.micro)),
        r => panic!("expected an image refusal, got {:?}", r.map(|r| r.end_pc)),
    }
    assert_eq!(vu.state, st0);
    assert_eq!(vu.mem[7], 42);
}
