//! What the recorded fields ask of a GS: every state combination a draw uses, counted, so the GPU
//! side implements what the game uses and says what it does not.
//!   cargo run --release -p gs --example census -- DIR...
use std::collections::BTreeMap;

use gs::Gs;
use gs::record::{Field, Priv, Recording, State, replay};

fn main() {
    let mut count: BTreeMap<String, u64> = BTreeMap::new();
    for d in std::env::args().skip(1) {
        let rec = Recording::new(&d);
        for f in rec.fields() {
            let Ok(st) = State::read(&rec.state_path(f - 1)) else { continue };
            let field = Field::read(&rec.field_path(f)).unwrap();
            let mut g = Gs::new();
            st.apply(&mut g);
            g.rasterize = true;
            g.draws = Some(Vec::new());
            let mut pr: Priv = st.privr;
            replay(&mut g, &field, &mut pr);
            let draws = g.draws.take().unwrap();
            let mut fbs = std::collections::BTreeSet::new();
            for d in &draws {
                let c = &d.ctx;
                let mut add = |k: String| *count.entry(k).or_default() += 1;
                add(format!("kind {:?} iip {} fst {}", d.kind, c.iip, c.fst));
                add(format!("frame fbp {} fbw {} psm {:#x} fbmsk {:#x}", c.fbp, c.fbw, c.fpsm, c.fbmsk));
                fbs.insert((c.fbp, c.fbw));
                add(format!(
                    "z zte {} ztst {} zbp {} zpsm {:#x} zmsk {}",
                    c.zte, c.ztst, c.zbp, c.zpsm, c.zmsk
                ));
                add(format!("atest ate {} atst {} aref {} afail {}", c.ate, c.atst, c.aref, c.afail));
                add(format!(
                    "date {} datm {} pabe {} fba {} dthe {} colclamp {}",
                    c.date, c.datm, c.pabe, c.fba, c.dthe, c.colclamp
                ));
                if c.abe {
                    add(format!(
                        "blend A{} B{} C{} D{} fix {}",
                        c.a_a,
                        c.a_b,
                        c.a_c,
                        c.a_d,
                        if c.a_c == 2 { c.fix } else { 0 }
                    ));
                } else {
                    add("blend off".into());
                }
                add(format!("fge {}", c.fge));
                if c.tme {
                    let t = &c.tex;
                    add(format!(
                        "tex psm {:#x} tfx {} tcc {} linear {} wms {} wmt {} cpsm {:#x}",
                        t.psm,
                        t.tfx,
                        t.tcc,
                        t.linear,
                        t.wms,
                        t.wmt,
                        t.cpsm & 0xFF
                    ));
                    if c.fbp <= t.tbp + 1 && t.tbp < c.fbp + 2048 && t.psm < 0x10 {
                        add(format!(
                            "tex at a frame buffer: tbp {} tbw {} psm {:#x} (draw fbp {})",
                            t.tbp, t.tbw, t.psm, c.fbp
                        ));
                    }
                }
            }
            *count.entry(format!("fields; draws {}", draws.len())).or_default() += 1;
            *count
                .entry(format!("drawn-into-texture kicks {}", g.stats.drawn_into_texture))
                .or_default() += 1;
            *count.entry(format!("frame buffers {fbs:?}")).or_default() += 1;
            *count.entry(format!("display {:?}", gs::display::rect(&pr))).or_default() += 1;
        }
    }
    for (k, v) in &count {
        println!("{v:>8}  {k}");
    }
}
