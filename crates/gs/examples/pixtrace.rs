//! Which draws of a recorded field wrote a pixel of the displayed frame: the field replayed from
//! the state before it, then its draws again one at a time, the pixel after each that changed it.
//!   cargo run --release -p gs --example pixtrace -- DIR FIELD X Y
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
    let (px, py): (i32, i32) = (a[3].parse().unwrap(), a[4].parse().unwrap());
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
    // the run of consecutive fields ending at f, from the state before its first
    let mut s0 = f;
    while !rec.state_path(s0 - 1).exists() {
        s0 -= 1;
    }
    let st0 = State::read(&rec.state_path(s0 - 1)).unwrap();
    let mut g0 = Gs::new();
    st0.apply(&mut g0);
    let mut pr0 = st0.privr;
    for h in s0..f {
        let fl = Field::read(&rec.field_path(h)).unwrap();
        let uses = fl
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
        g0.rasterize = true;
        g0.sampler_script = Some(SamplerScript::new(uses));
        replay(&mut g0, &fl, &mut pr0);
    }
    let mut before = st0;
    before.mem.copy_from_slice(&g0.mem.bytes);
    before.privr = pr0;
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
    let mut g = g0;
    g.rasterize = true;
    g.sampler_script = Some(SamplerScript::new(uses));
    g.draws = Some(Vec::new());
    let mut pr = before.privr;
    replay(&mut g, &field, &mut pr);
    let r = gs::display::rect(&pr).unwrap();
    println!("display {r:?}");
    let draws = g.draws.take().unwrap();
    let mut h: std::collections::BTreeMap<(u32, u32), usize> = Default::default();
    for d in &draws {
        *h.entry((d.ctx.fbp, d.ctx.fbmsk)).or_default() += 1;
    }
    println!("{} draws; (fbp, fbmsk) -> count {h:?}", draws.len());
    // the buffer this field draws (shown at the next field), unless BUF says otherwise
    let main = h.iter().max_by_key(|(_, c)| **c).map(|(k, _)| k.0).unwrap();
    let bp = std::env::var("BUF").ok().and_then(|s| s.parse().ok()).unwrap_or(main);
    let (bw, psm) = (r.fbw, r.psm);
    println!("tracing buffer {bp}");
    let (x, y) = (px + r.dbx as i32, py + r.dby as i32);
    let mut m = LocalMem::new();
    m.bytes.copy_from_slice(&before.mem);
    let mut st = gs::gs::Stats::default();
    let mut last = m.rd(psm, bp, bw, x, y);
    println!("before {last:08x}; final (replay) {:08x}", g.mem.rd(psm, bp, bw, x, y));
    for (k, d) in draws.iter().enumerate() {
        gs::soft::draw(&mut m, &mut st, &d.ctx, d.kind, &d.v);
        let now = m.rd(psm, bp, bw, x, y);
        if now != last || std::env::var("ALL").is_ok() && d.ctx.fbp == bp {
            println!(
                "draw {k} {:?} prim {:#x} wrote {now:08x} rgba {:?} abe {} A{}B{}C{}D{} fix {} tme {} tbp {} tbw {} tpsm {:#x} fst {} zte {} ztst {} fbmsk {:08x} v0 ({},{}) v2 ({},{})",
                d.kind,
                d.ctx.prim,
                (d.v[2].r, d.v[2].g, d.v[2].b, d.v[2].a),
                d.ctx.abe,
                d.ctx.a_a,
                d.ctx.a_b,
                d.ctx.a_c,
                d.ctx.a_d,
                d.ctx.fix,
                d.ctx.tme,
                d.ctx.tex.tbp,
                d.ctx.tex.tbw,
                d.ctx.tex.psm,
                d.ctx.fst,
                d.ctx.zte,
                d.ctx.ztst,
                d.ctx.fbmsk,
                (d.v[0].x - d.ctx.ofx) / 16,
                (d.v[0].y - d.ctx.ofy) / 16,
                (d.v[2].x - d.ctx.ofx) / 16,
                (d.v[2].y - d.ctx.ofy) / 16
            );
            last = now;
        }
    }
    let _ = Priv::default();
    // the draws into the buffer: their screen extents and Z tests, by context
    let mut ctxs: std::collections::BTreeMap<String, (usize, i32, i32, i32, i32, u32, u32)> = Default::default();
    for d in draws.iter().filter(|d| d.ctx.fbp == bp) {
        let k = format!(
            "{:?} zte {} ztst {} zmsk {} zbp {} zpsm {:#x} sc ({},{})-({},{}) of ({},{}) ate {} atst {} afail {} date {}",
            d.kind,
            d.ctx.zte,
            d.ctx.ztst,
            d.ctx.zmsk,
            d.ctx.zbp,
            d.ctx.zpsm,
            d.ctx.scx0,
            d.ctx.scy0,
            d.ctx.scx1,
            d.ctx.scy1,
            d.ctx.ofx / 16,
            d.ctx.ofy / 16,
            d.ctx.ate,
            d.ctx.atst,
            d.ctx.afail,
            d.ctx.date
        );
        let e = ctxs.entry(k).or_insert((0, i32::MAX, i32::MAX, i32::MIN, i32::MIN, u32::MAX, 0));
        e.0 += 1;
        for v in &d.v[..if d.kind == gs::gs::Kind::Sprite { 2 } else { 3 }] {
            let (x, y) = ((v.x - d.ctx.ofx) / 16, (v.y - d.ctx.ofy) / 16);
            e.1 = e.1.min(x);
            e.2 = e.2.min(y);
            e.3 = e.3.max(x);
            e.4 = e.4.max(y);
            e.5 = e.5.min(v.z);
            e.6 = e.6.max(v.z);
        }
    }
    if std::env::var("VTX").is_ok() {
        let mut vh: std::collections::BTreeMap<(i32, i32, bool), usize> = Default::default();
        for d in draws.iter().filter(|d| d.ctx.fbp == bp && d.kind == gs::gs::Kind::Triangle) {
            for v in &d.v {
                *vh.entry((v.x, v.y, d.ctx.ate)).or_default() += 1;
            }
        }
        let mut l: Vec<_> = vh.into_iter().collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.1));
        println!("{} distinct vertex positions; top: {:?}", l.len(), &l[..l.len().min(20)]);
    }
    for (k, v) in ctxs {
        println!("{:6} x {}..{} y {}..{} z {:#x}..{:#x}  {k}", v.0, v.1, v.3, v.2, v.4, v.5, v.6);
    }
}
