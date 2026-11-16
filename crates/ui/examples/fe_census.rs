//! What a recorded front-end field holds, path by path: each GIF tag (path, NLOOP, FLG, PRE/PRIM,
//! NREG, the registers) in order, runs of equal tags folded, the PATH1 kicks and the privileged
//! writes. The map for building a field on this side.
//!   cargo run --release -p ui --example fe_census -- REC_DIR FIELD [max]
use gs::record::{Event, Field, Recording};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rec = Recording::new(&a[1]);
    let f: u32 = a[2].parse().unwrap();
    let max: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(400);
    let field = Field::read(&rec.field_path(f)).unwrap();
    let mut words = [0usize; 4];
    let ad = std::env::var_os("FE_CENSUS_DATA").is_some();
    let mut last = String::new();
    let mut run = 0;
    let mut shown = 0;
    let mut flush = |last: &str, run: usize, shown: &mut usize| {
        if !last.is_empty() && *shown < max {
            println!("{last}{}", if run > 1 { format!("  x{run}") } else { String::new() });
            *shown += 1;
        }
    };
    for e in &field.events {
        let line = match e {
            Event::Data { path, words: w } => {
                words[*path as usize & 3] += w.len();
                if ad && *path != 3 && shown < max {
                    // the A+D pairs and vertex words, a quadword a line (the tag's own line is the Tag event)
                    for q in w.chunks(4) {
                        if q.len() == 4 {
                            println!("    {:08x} {:08x} {:08x} {:08x}", q[0], q[1], q[2], q[3]);
                        }
                    }
                }
                continue;
            }
            Event::Tag { path, tag } => {
                let lo = tag[0] as u64 | (tag[1] as u64) << 32;
                let nloop = lo & 0x7FFF;
                let eop = lo >> 15 & 1;
                let pre = lo >> 46 & 1;
                let prim = lo >> 47 & 0x7FF;
                let flg = lo >> 58 & 3;
                let nreg = (lo >> 60) & 0xF;
                let regs = tag[2] as u64 | (tag[3] as u64) << 32;
                let nr = if nreg == 0 { 16 } else { nreg };
                let r: Vec<String> = (0..nr).map(|i| format!("{:x}", regs >> (4 * i) & 0xF)).collect();
                format!(
                    "P{path} nloop {nloop} eop {eop} flg {flg}{} regs [{}]",
                    if pre == 1 { format!(" prim {prim:#x}") } else { String::new() },
                    r.join(" ")
                )
            }
            Event::Kick1 => "kick1".into(),
            Event::GifReset => "gif reset".into(),
            Event::Priv { off, value } => format!("priv {off:#x} = {value:#x}"),
            Event::Vsync(v) => format!("vsync field {} kicks {} pixels {}", v.field, v.kicks, v.pixels),
            Event::Tex(_) | Event::TexUse { .. } => continue,
        };
        if line == last {
            run += 1;
        } else {
            flush(&last, run, &mut shown);
            last = line;
            run = 1;
        }
    }
    flush(&last, run, &mut shown);
    println!("words by path: {words:?}");
}
