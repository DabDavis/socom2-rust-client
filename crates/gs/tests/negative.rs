//! Negative controls for tests/recorded.rs: errors planted in the model (`gs::PLANT`) must be
//! caught by the same comparisons. A test binary of its own, the plant being process-wide.
//! - 1: 8-bit CLUTs loaded without their entries' swizzle -> the model's decodes differ from
//!   the textures gs.c's sampler read;
//! - 2: the blend's A and B swapped in the software rasteriser -> local memory after the field
//!   differs from gs.c's, even with gs.c's own textures sampled.
//!
//! Each plant runs on the first recorded field that exercises it, and the same field must agree
//! without it. SKIPs without recordings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gs::Gs;
use gs::gs::SamplerScript;
use gs::record::{Event, Field, Recording, State};
use gs::tex::Texture;

fn recordings() -> Vec<Recording> {
    let root = std::env::var_os("SOCOM_GS_RECORD")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-gs"));
    let mut out = Vec::new();
    let mut dirs = vec![root];
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut has = false;
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("field_")) {
                has = true;
            }
        }
        if has {
            out.push(Recording::new(d));
        }
    }
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

struct Outcome {
    /// textures gs.c sampled that the model's own decode does not reproduce
    tex_differ: u32,
    /// bytes of local memory that differ from gs.c's after the field
    mem_differ: usize,
}

/// The field replayed from the state before it; `faithful`: with gs.c's sampler inputs.
fn replay(rec: &Recording, f: u32, faithful: bool) -> Option<Outcome> {
    let mut dict: HashMap<u32, Arc<Texture>> = HashMap::new();
    let mut field = None;
    for g in rec.fields() {
        if g > f {
            break;
        }
        let fl = Field::read(&rec.field_path(g)).ok()?;
        for e in &fl.events {
            if let Event::Tex(t) = e {
                dict.insert(
                    t.serial,
                    Arc::new(Texture {
                        w: t.w,
                        h: t.h,
                        px: t.px.clone(),
                        serial: (1 << 40) | t.serial as u64,
                    }),
                );
            }
        }
        field = Some(fl);
    }
    let field = field?;
    let before = State::read(&rec.state_path(f - 1)).ok()?;
    let after = State::read(&rec.state_path(f)).ok()?;
    let uses: Vec<(u32, Arc<Texture>)> = field
        .events
        .iter()
        .filter_map(|e| {
            if let Event::TexUse { kick, serial } = e {
                Some((*kick, dict.get(serial)?.clone()))
            } else {
                None
            }
        })
        .collect();
    let mut g = Gs::new();
    before.apply(&mut g);
    g.rasterize = true;
    let tex_differ = Arc::new(std::sync::Mutex::new(0u32));
    if faithful {
        g.sampler_script = Some(SamplerScript::new(uses));
    } else {
        let td = tex_differ.clone();
        let mut i = 0;
        let uses = uses.clone();
        g.kick_hook = Some(Box::new(move |n, _k, ctx, _v, _m, _c| {
            while i < uses.len() && uses[i].0 < n {
                i += 1;
            }
            if i < uses.len() && uses[i].0 == n && ctx.tme && ctx.texture.as_ref().is_some_and(|t| t.px != uses[i].1.px) {
                *td.lock().unwrap() += 1;
            }
        }));
    }
    let mut pr = before.privr;
    gs::record::replay(&mut g, &field, &mut pr);
    let mem_differ = g.mem.bytes.iter().zip(&after.mem).filter(|(a, b)| a != b).count();
    let tex_differ = *tex_differ.lock().unwrap();
    Some(Outcome { tex_differ, mem_differ })
}

#[test]
fn planted_errors_are_caught() {
    let recs = recordings();
    if recs.is_empty() {
        eprintln!("SKIP: no GS recordings");
        return;
    }
    // 1: the CLUT swizzle, on the first field where it changes a decode gs.c's sampler read
    let mut caught = None;
    'clut: for rec in &recs {
        for f in rec.fields() {
            gs::PLANT.store(1, Ordering::Relaxed);
            let Some(bad) = replay(rec, f, false) else { continue };
            gs::PLANT.store(0, Ordering::Relaxed);
            if bad.tex_differ > 0 {
                let good = replay(rec, f, false).unwrap();
                eprintln!(
                    "CLUT swizzle planted: {} {f}: {} sampled textures differ from gs.c's (unplanted: {})",
                    rec.dir.display(),
                    bad.tex_differ,
                    good.tex_differ
                );
                caught = Some((bad.tex_differ, good.tex_differ));
                break 'clut;
            }
        }
    }
    gs::PLANT.store(0, Ordering::Relaxed);
    let (bad, good) = caught.expect("no recorded field caught the planted CLUT swizzle error");
    assert!(bad > good);

    // 2: the blend, on the first field whose memory it changes, with gs.c's own textures
    let mut caught = None;
    'blend: for rec in &recs {
        for f in rec.fields() {
            gs::PLANT.store(2, Ordering::Relaxed);
            let Some(bad) = replay(rec, f, true) else { continue };
            gs::PLANT.store(0, Ordering::Relaxed);
            if bad.mem_differ > 0 {
                let good = replay(rec, f, true).unwrap();
                eprintln!(
                    "blend planted: {} {f}: {} bytes of memory differ from gs.c's (unplanted: {})",
                    rec.dir.display(),
                    bad.mem_differ,
                    good.mem_differ
                );
                caught = Some((bad.mem_differ, good.mem_differ));
                break 'blend;
            }
        }
    }
    gs::PLANT.store(0, Ordering::Relaxed);
    let (bad, good) = caught.expect("no recorded field caught the planted blend error");
    assert_eq!(good, 0, "the field must agree without the plant");
    assert!(bad > 0);
}
