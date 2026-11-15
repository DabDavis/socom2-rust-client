//! The GS model held to socom2-native-port's gs.c on fields recorded from the port running the
//! game (`PLAT_GS_RECORD`, its platform/gsrec.h). Each recorded field is replayed from the state
//! gs.c had at the VBlank before it, rasterising in software (`gs::soft`, gs.c's pipeline), twice:
//!
//! 1. **the model as it stands**: its own texture decode. The GIF tags the parser took must be
//!    gs.c's, tag for tag; the kicks, the pixels reaching the pipeline and those written, gs.c's
//!    counts; and every texture gs.c's sampler read (a TEXUSE) is compared with the model's decode
//!    at that kick. A texture that differs must be one the game DREW into (its blocks written by
//!    drawing this field): gs.c's decode cache sees transfers only, so it samples such a texture
//!    stale -- gs.c's approximation, not the model's. Any other difference fails.
//! 2. **with gs.c's sampler inputs** (`SamplerScript`: the decodes the recording names at each
//!    kick): everything else is then the model's, and must agree EXACTLY -- the whole 4 MiB of
//!    local memory, the registers, the CLUT buffer, the vertex queue, the transfer, the GIF paths
//!    at the VBlank after, and the displayed frame against the port's own PPM, byte for byte.
//!
//! Recordings are read from `$SOCOM_GS_RECORD` (default `$HOME/.cache/socom-gs/`): every
//! directory under it holding `field_*.bin`. Without any, the test prints SKIP and passes.
//! `GS_FIELDS=n` limits each recording to its first n fields.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gs::Gs;
use gs::gs::SamplerScript;
use gs::record::{Event, Field, Priv, Recording, State, read_ppm};
use gs::tex::Texture;

pub fn recordings() -> Vec<Recording> {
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

/// gs.c's decodes by number, gathered from the recording's TEX events so far.
type Dict = HashMap<u32, Arc<Texture>>;

#[derive(Default)]
struct TexCheck {
    /// kick -> gs.c's decode sampled from it on
    uses: Vec<(u32, u32)>,
    idx: usize,
    cur: u32,
    compared: u32,
    same: u32,
    stale_drawn: u32,
    unexplained: u32,
    notes: Vec<String>,
}

struct Run {
    gs: Gs,
    privr: Priv,
    problems: Vec<String>,
    tex: TexCheck,
    tags: usize,
}

fn run(field: &Field, before: &State, dict: &Dict, faithful: bool) -> Run {
    let mut gs = Gs::new();
    before.apply(&mut gs);
    gs.rasterize = true;
    gs.tag_log = Some(Vec::new());
    let uses: Vec<(u32, u32)> = field
        .events
        .iter()
        .filter_map(|e| {
            if let Event::TexUse { kick, serial } = e {
                Some((*kick, *serial))
            } else {
                None
            }
        })
        .collect();
    let mut problems = Vec::new();
    if faithful {
        let mut v = Vec::new();
        for &(k, s) in &uses {
            match dict.get(&s) {
                Some(t) => v.push((k, t.clone())),
                None => problems.push(format!("decode {s} named at kick {k} has no TEX in the recording")),
            }
        }
        gs.sampler_script = Some(SamplerScript::new(v));
    }
    let tc = Rc::new(RefCell::new(TexCheck {
        uses,
        ..Default::default()
    }));
    if !faithful {
        // the model's decode against gs.c's at every kick a TEXUSE names, and at the first
        // textured kick after any context change
        let tc = tc.clone();
        let dict = dict.clone();
        let mut last_ctx = 0u64;
        gs.kick_hook = Some(Box::new(move |n, _kind, ctx, _v, _mem, _clut| {
            let mut tc = tc.borrow_mut();
            let mut fresh = false;
            while tc.idx < tc.uses.len() && tc.uses[tc.idx].0 <= n {
                tc.cur = tc.uses[tc.idx].1;
                tc.idx += 1;
                fresh = true;
            }
            if !ctx.tme || (!fresh && ctx.serial == last_ctx) {
                return;
            }
            last_ctx = ctx.serial;
            let (Some(mine), Some(theirs)) = (ctx.texture.as_ref(), dict.get(&tc.cur)) else {
                return;
            };
            tc.compared += 1;
            if mine.px == theirs.px {
                tc.same += 1;
                return;
            }
            // classified once the field's drawing is known (run's end)
            tc.notes.push(format!("{n}:{:x}:{}x{}", ctx.tex.tbp, mine.w, mine.h));
        }));
    }
    let mut privr = before.privr;
    let mut want_tags = Vec::new();
    let mut got_tags = Vec::new();
    for e in &field.events {
        match e {
            Event::Data { path, words } => gs.gif_feed(*path as usize & 3, words),
            Event::Tag { path, tag } => want_tags.push((*path, *tag)),
            Event::Kick1 => gs.path1_kick(),
            Event::GifReset => gs.gif_reset(),
            Event::Priv { off, value } => privr.set(*off, *value),
            Event::Vsync(v) => privr = v.privr,
            Event::Tex(_) | Event::TexUse { .. } => {}
        }
        got_tags.append(gs.tag_log.as_mut().unwrap());
    }
    if got_tags != want_tags {
        let i = got_tags
            .iter()
            .zip(&want_tags)
            .position(|(a, b)| a != b)
            .unwrap_or(got_tags.len().min(want_tags.len()));
        problems.push(format!(
            "tags: {} parsed, {} recorded, first difference at {i}",
            got_tags.len(),
            want_tags.len()
        ));
    }
    let vs = field.vsync().expect("a field ends with its VSYNC");
    let st = gs.stats;
    if (st.kicks, st.pixels, st.written) != (vs.kicks, vs.pixels, vs.written) {
        problems.push(format!(
            "counters: kicks/pixels/written {}/{}/{} against gs.c's {}/{}/{}",
            st.kicks, st.pixels, st.written, vs.kicks, vs.pixels, vs.written
        ));
    }
    gs.kick_hook = None;
    let mut tex = std::mem::take(&mut *tc.borrow_mut());
    // classify the texture differences now the field's drawing is known
    let notes = std::mem::take(&mut tex.notes);
    for n in notes {
        let mut it = n.split(':');
        let (kick, tbp) = (it.next().unwrap().to_string(), u32::from_str_radix(it.next().unwrap(), 16).unwrap());
        // the texture's blocks: TBP's page onward, as many blocks as its size spans (a texture is
        // at most 1024 x 1024 x 4 bytes: 16384 blocks)
        let size = it.next().unwrap();
        let (w, h) = size
            .split_once('x')
            .map(|(a, b)| (a.parse::<u32>().unwrap(), b.parse::<u32>().unwrap()))
            .unwrap();
        let nblk = ((w * h * 4) / 256).clamp(1, 16384);
        let drawn = (tbp..tbp + nblk).any(|b| gs.mem.drawn[(b & 16383) as usize]);
        if drawn {
            tex.stale_drawn += 1;
        } else {
            tex.unexplained += 1;
            if tex.notes.len() < 5 {
                tex.notes.push(format!(
                    "kick {kick}: tbp {tbp:#x} {size}: differs from gs.c's decode, and nothing drew there"
                ));
            }
        }
    }
    Run {
        gs,
        privr,
        problems,
        tex,
        tags: got_tags.len(),
    }
}

/// The exact comparisons at the VBlank after: memory, registers, CLUT, queue, paths, frame.
fn compare_after(rec: &Recording, f: u32, r: &Run, problems: &mut Vec<String>) -> (String, String) {
    let gs = &r.gs;
    let mut memnote = String::from("no state after");
    if let Ok(after) = State::read(&rec.state_path(f)) {
        let diff: Vec<usize> = gs
            .mem
            .bytes
            .iter()
            .zip(&after.mem)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        memnote = if diff.is_empty() {
            "4 MiB equal".into()
        } else {
            format!("{} bytes differ", diff.len())
        };
        if !diff.is_empty() {
            let mut blocks: Vec<usize> = diff.iter().map(|i| i / 256).collect();
            blocks.dedup();
            problems.push(format!(
                "memory: {} bytes in {} blocks differ, first at {:#x} (block {})",
                diff.len(),
                blocks.len(),
                diff[0],
                diff[0] / 256
            ));
        }
        if gs.regs != after.regs {
            let (a, b) = (gs.regs.to_array(), after.regs.to_array());
            let i = a.iter().zip(&b).position(|(x, y)| x != y).unwrap();
            problems.push(format!("registers: #{i} {:#x} against gs.c's {:#x}", a[i], b[i]));
        }
        if gs.clut.c32[..] != after.clut32[..] || gs.clut.c16[..] != after.clut16[..] {
            problems.push("the CLUT buffer differs".into());
        }
        if gs.nv != after.nv as usize || gs.vq[..gs.nv] != after.vq[..gs.nv] || gs.q.to_bits() != after.q.to_bits() {
            problems.push("the vertex queue or Q differs".into());
        }
        // a path's held words beyond nq are stale in both (gif.c's fast paths read in place)
        for (p, (a, b)) in gs.paths.iter().zip(&after.paths).enumerate() {
            let n = a.nq as usize;
            if (a.nloop, a.nloop0, a.nreg, a.flg, a.eop, a.regs, a.reg_i, a.nq, a.in_tag, &a.q[..n])
                != (
                    b.nloop,
                    b.nloop0,
                    b.nreg,
                    b.flg,
                    b.eop,
                    b.regs,
                    b.reg_i,
                    b.nq,
                    b.in_tag,
                    &b.q[..b.nq as usize],
                )
            {
                problems.push(format!("GIF path {p}: {a:?} against gs.c's {b:?}"));
            }
        }
        let (a, b) = (gs.trx, after.trx);
        if (a.x, a.y, a.active, a.bits, a.nbits) != (b.x, b.y, b.active, b.bits, b.nbits) {
            problems.push(format!("transfer: {a:?} against gs.c's {b:?}"));
        }
        if r.privr != after.privr {
            problems.push("privileged registers differ".into());
        }
    }
    let mut framenote = String::from("no frame");
    if let Ok((w, h, rgb)) = read_ppm(&rec.frame_path(f)) {
        match gs::display::rect(&r.privr) {
            Some(d) if (d.w, d.h) == (w, h) => {
                let mine = gs::display::read_rgb(&gs.mem, &d);
                let bad = mine.chunks(3).zip(rgb.chunks(3)).filter(|(a, b)| a != b).count();
                framenote = format!("frame {w}x{h} {} differ", bad);
                if bad != 0 {
                    problems.push(framenote.clone());
                }
            }
            d => problems.push(format!("frame: the port's is {w}x{h}, the display registers say {d:?}")),
        }
    }
    (memnote, framenote)
}

#[test]
fn recorded_fields_agree_with_gs_c() {
    let recs = recordings();
    if recs.is_empty() {
        eprintln!("SKIP: no GS recordings ($SOCOM_GS_RECORD or ~/.cache/socom-gs)");
        return;
    }
    let limit: usize = std::env::var("GS_FIELDS").ok().and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let (mut failed, mut n) = (0, 0);
    let mut tot = (0u32, 0u32, 0u32, 0u32);
    for rec in &recs {
        eprintln!("{}:", rec.dir.display());
        let mut dict: Dict = HashMap::new();
        for f in rec.fields().into_iter().take(limit) {
            let field = Field::read(&rec.field_path(f)).expect("field");
            for e in &field.events {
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
            let Ok(before) = State::read(&rec.state_path(f - 1)) else {
                eprintln!("  field {f}: no state before it, not replayed");
                continue;
            };
            n += 1;
            // 1: the model as it stands
            let mut a = run(&field, &before, &dict, false);
            let mut problems = std::mem::take(&mut a.problems);
            let t = &a.tex;
            if t.unexplained != 0 {
                problems.push(format!(
                    "textures: {} of {} differ from gs.c's decode with nothing drawn there",
                    t.unexplained, t.compared
                ));
                problems.extend(t.notes.iter().cloned());
            }
            let mut model_problems = Vec::new();
            let (mem_a, frame_a) = compare_after(rec, f, &a, &mut model_problems);
            // 2: gs.c's sampler inputs
            let mut b = run(&field, &before, &dict, true);
            problems.append(&mut b.problems);
            let (mem_b, frame_b) = compare_after(rec, f, &b, &mut problems);
            tot.0 += t.compared;
            tot.1 += t.same;
            tot.2 += t.stale_drawn;
            tot.3 += t.unexplained;
            eprintln!(
                "  field {f}: {} kicks, {} tags; textures {} compared, {} equal, {} stale in gs.c (drawn into); \
                 own decode: {mem_a}, {frame_a}; gs.c's textures: {mem_b}, {frame_b}{}",
                a.gs.stats.kicks,
                a.tags,
                t.compared,
                t.same,
                t.stale_drawn,
                if problems.is_empty() { "  AGREES" } else { "" }
            );
            for p in &problems {
                eprintln!("    {p}");
            }
            failed += !problems.is_empty() as usize;
        }
    }
    eprintln!(
        "textures over all fields: {} compared, {} equal, {} stale in gs.c (drawn into), {} unexplained",
        tot.0, tot.1, tot.2, tot.3
    );
    assert!(n > 0, "recordings found but no field replayable");
    assert_eq!(failed, 0, "{failed} of {n} fields disagree with gs.c");
}
