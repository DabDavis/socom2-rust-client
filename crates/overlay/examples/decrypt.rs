//! Runs the disc's boot and reports what it called and what it loaded:
//!
//! ```text
//! cargo run --release -p overlay --example decrypt [iso] [--trace]
//! ```
//!
//! `--trace` prints each stand-in's call; `$OVERLAY_PROFILE` set prints a sampled profile
//! (`pc samples`, about one per thousand instructions); `$OUT` set writes the images there.
//! Unchecked (`overlay::boot`): the checked, cached path is `overlay::overlays`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let trace = args.iter().any(|a| a == "--trace");
    let iso = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .cloned()
        .or_else(|| std::env::var("SOCOM_ISO").ok())
        .unwrap_or_else(|| "run/socom.iso".into());
    let mut disc = iso::Iso::open(&iso).unwrap_or_else(|e| panic!("{iso}: {e}"));
    let elf = disc.read("SCUS_972.75").expect("SCUS_972.75");
    let dnas = disc.read("OVERLAY/REL/DNAS.BIN").expect("DNAS.BIN");
    let zdb = disc.read("RUN/RAW/APACHE00.ZDB").expect("APACHE00.ZDB");
    let t = std::time::Instant::now();
    let m = match overlay::boot(&elf, &dnas, &zdb, trace) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("{} instructions, {:.1} s", m.cpu.insns, t.elapsed().as_secs_f64());
    for (k, v) in &m.calls {
        eprintln!("{v:>8} {k}");
    }
    if let Some(p) = &m.profile {
        let mut v: Vec<_> = p.iter().collect();
        v.sort_by_key(|x| std::cmp::Reverse(*x.1));
        for (pc, n) in v {
            println!("{pc:#x} {n}");
        }
    }
    for (at, b) in &m.loaded {
        eprintln!("loaded {at:#x}: {} bytes", b.len());
        if let Some(dir) = std::env::var_os("OUT") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{at:08x}.bin")), b).expect("write");
        }
    }
}
