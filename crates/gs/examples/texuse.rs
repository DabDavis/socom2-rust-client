//! Two recordings of one field (the live run's and gsreplay's) compared texture by texture: at
//! each kick, whether the decodes the two gs.c's sampled have the same texels.
//!   cargo run --release -p gs --example texuse -- DIR_A DIR_B FIELD
use std::collections::HashMap;

use gs::record::{Event, Field, Recording};

/// (kick, decode) uses of the field, and every decode so far: its TEX0 and texels
type Uses = (Vec<(u32, u32)>, HashMap<u32, (u64, Vec<u32>)>);

fn uses(dir: &str, f: u32) -> Uses {
    let rec = Recording::new(dir);
    let mut dict = HashMap::new();
    let mut u = Vec::new();
    for g in rec.fields() {
        if g > f {
            break;
        }
        let fl = Field::read(&rec.field_path(g)).unwrap();
        for e in &fl.events {
            match e {
                Event::Tex(t) => {
                    dict.insert(t.serial, (t.tex0, t.px.clone()));
                }
                Event::TexUse { kick, serial } if g == f => u.push((*kick, *serial)),
                _ => {}
            }
        }
    }
    (u, dict)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f: u32 = a[3].parse().unwrap();
    let (ua, da) = uses(&a[1], f);
    let (ub, db) = uses(&a[2], f);
    let at = |u: &Vec<(u32, u32)>, k: u32| u.iter().rev().find(|(kk, _)| *kk <= k).map(|x| x.1);
    let kicks: Vec<u32> = ua
        .iter()
        .chain(ub.iter())
        .map(|x| x.0)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut differ = 0;
    for k in kicks {
        let (Some(sa), Some(sb)) = (at(&ua, k), at(&ub, k)) else { continue };
        let (ta, tb) = (&da[&sa], &db[&sb]);
        if ta.1 != tb.1 {
            differ += 1;
            let n = ta.1.iter().zip(&tb.1).filter(|(x, y)| x != y).count();
            println!("kick {k}: tex0 {:016x} / {:016x}: {n} of {} texels differ", ta.0, tb.0, ta.1.len());
        }
    }
    println!("{differ} kicks sample different texels");
}
