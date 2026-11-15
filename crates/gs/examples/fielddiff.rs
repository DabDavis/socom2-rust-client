//! Where a replayed field's memory differs from gs.c's: each differing byte placed in the frame or
//! Z buffer a draw used, as a pixel, with the draws that reached that pixel.
//!   cargo run --release -p gs --example fielddiff -- DIR FIELD [max]
use std::collections::HashMap;
use std::sync::Arc;

use gs::Gs;
use gs::gs::SamplerScript;
use gs::mem::LocalMem;
use gs::record::{Event, Field, Priv, Recording, State, replay};
use gs::tex::Texture;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rec = Recording::new(&a[1]);
    let f: u32 = a[2].parse().unwrap();
    let max: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut dict = HashMap::new();
    let mut field = None;
    for g in rec.fields() {
        if g > f {
            break;
        }
        let fl = Field::read(&rec.field_path(g)).unwrap();
        for e in &fl.events {
            if let Event::Tex(t) = e {
                dict.insert(
                    t.serial,
                    Arc::new(Texture {
                        w: t.w,
                        h: t.h,
                        px: t.px.clone(),
                        serial: t.serial as u64,
                    }),
                );
            }
        }
        field = Some(fl);
    }
    let field = field.unwrap();
    let before = State::read(&rec.state_path(f - 1)).unwrap();
    let after = State::read(&rec.state_path(f)).unwrap();
    let uses = field
        .events
        .iter()
        .filter_map(|e| {
            if let Event::TexUse { kick, serial } = e {
                Some((*kick, dict[serial].clone()))
            } else {
                None
            }
        })
        .collect();
    let mut g = Gs::new();
    before.apply(&mut g);
    g.rasterize = true;
    g.sampler_script = Some(SamplerScript::new(uses));
    g.draws = Some(Vec::new());
    let mut pr = Priv::default();
    replay(&mut g, &field, &mut pr);
    let draws = g.draws.take().unwrap();
    let mut bufs: Vec<(u32, u32, u32)> = Vec::new();
    for d in &draws {
        for b in [(d.ctx.fbp, d.ctx.fbw, d.ctx.fpsm), (d.ctx.zbp, d.ctx.fbw, d.ctx.zpsm)] {
            if !bufs.contains(&b) {
                bufs.push(b);
            }
        }
    }
    let diff: Vec<usize> = g
        .mem
        .bytes
        .iter()
        .zip(&after.mem)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect();
    println!("{} bytes differ; buffers {bufs:?}", diff.len());
    // place each differing word in a buffer
    let mut shown = 0;
    'outer: for &(bp, bw, psm) in &bufs {
        let bpp = gs::mem::psm::bits(psm).max(16) / 8;
        for y in 0..512 {
            for x in 0..(bw as i32 * 64) {
                let addr = match bpp {
                    4 | 3 => gs::mem::pa32(x, y, bp, bw, psm >= 0x30) as usize * 4,
                    _ => gs::mem::pa16(x, y, bp, bw, psm & 8 != 0, psm >= 0x30) as usize * 2,
                };
                if (addr..addr + bpp as usize).any(|i| g.mem.bytes[i] != after.mem[i]) {
                    let mine = g.mem.rd(psm, bp, bw, x, y);
                    let mut m2 = LocalMem::new();
                    m2.bytes.copy_from_slice(&after.mem);
                    let theirs = m2.rd(psm, bp, bw, x, y);
                    println!("buf {bp} psm {psm:#x} ({x},{y}): mine {mine:08x} gs.c {theirs:08x}");
                    if std::env::var("TRACE").is_ok() {
                        // the draws again, one at a time from the state before, the pixel after each that changed it
                        let mut m = LocalMem::new();
                        m.bytes.copy_from_slice(&before.mem);
                        let mut st = gs::gs::Stats::default();
                        let mut last = m.rd(psm, bp, bw, x, y);
                        for (k, d) in draws.iter().enumerate() {
                            gs::soft::draw(&mut m, &mut st, &d.ctx, d.kind, &d.v);
                            let now = m.rd(psm, bp, bw, x, y);
                            if now != last {
                                println!(
                                    "   kick {k} {:?} wrote {now:08x} (abe {} A{}B{}C{}D{} fix {} tme {} psm {:#x} linear {} fst {} tbp {})",
                                    d.kind,
                                    d.ctx.abe,
                                    d.ctx.a_a,
                                    d.ctx.a_b,
                                    d.ctx.a_c,
                                    d.ctx.a_d,
                                    d.ctx.fix,
                                    d.ctx.tme,
                                    d.ctx.tex.psm,
                                    d.ctx.tex.linear,
                                    d.ctx.fst,
                                    d.ctx.tex.tbp
                                );
                                last = now;
                            }
                        }
                        continue;
                    }
                    for (k, d) in draws.iter().enumerate() {
                        let xs: Vec<f64> = d.v.iter().map(|v| (v.x - d.ctx.ofx) as f64 / 16.0).collect();
                        let ys: Vec<f64> = d.v.iter().map(|v| (v.y - d.ctx.ofy) as f64 / 16.0).collect();
                        let (x0, x1) = (
                            xs.iter().cloned().fold(f64::MAX, f64::min),
                            xs.iter().cloned().fold(f64::MIN, f64::max),
                        );
                        let (y0, y1) = (
                            ys.iter().cloned().fold(f64::MAX, f64::min),
                            ys.iter().cloned().fold(f64::MIN, f64::max),
                        );
                        if (x as f64) >= x0 - 1.0
                            && (x as f64) <= x1 + 1.0
                            && (y as f64) >= y0 - 1.0
                            && (y as f64) <= y1 + 1.0
                            && (d.ctx.fbp == bp || d.ctx.zbp == bp)
                        {
                            println!("   draw {k} {:?} prim {:#x} v {:?}", d.kind, d.ctx.prim, d.v);
                            println!(
                                "        abe {} A{}B{}C{}D{} tme {} tfx {} fst {} iip {} ate {} atst {} aref {} zte {} ztst {}",
                                d.ctx.abe,
                                d.ctx.a_a,
                                d.ctx.a_b,
                                d.ctx.a_c,
                                d.ctx.a_d,
                                d.ctx.tme,
                                d.ctx.tex.tfx,
                                d.ctx.fst,
                                d.ctx.iip,
                                d.ctx.ate,
                                d.ctx.atst,
                                d.ctx.aref,
                                d.ctx.zte,
                                d.ctx.ztst
                            );
                        }
                    }
                    shown += 1;
                    if shown >= max {
                        break 'outer;
                    }
                }
            }
        }
    }
}
