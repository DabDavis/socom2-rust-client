//! (lane vu1native) What `native_fuzz.rs` and `native_plant.rs` share: the random inputs, the both-ways launch,
//! the game's VU0 image off the disc, and the VU0 fuzz loop.
#![allow(dead_code)]

use std::collections::BTreeMap;
use vu::native::{self, Image, Refusal};
use vu::{Vu1, VuState};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    /// A float's bits: mostly ordinary magnitudes near 1 (where the routines' compares are live), and
    /// the raw patterns the clamp and DAZ act on.
    pub fn f(&mut self) -> u32 {
        match self.below(16) {
            0 => self.next() & 0x807F_FFFF,                 // exponent 0: denormals and +-0
            1 => self.next() | 0x7F80_0000,                 // exponent 255
            2 => (self.next() & 0x8000_0000) | 0x3F80_0000, // +-1
            3 => self.next(),                               // anything
            4 => 0,
            _ => (self.next() & 0x80FF_FFFF) | ((self.below(24) + 115) << 23),
        }
    }
}

pub fn state(rng: &mut Rng) -> VuState {
    let mut s = VuState::reset();
    for r in 1..32 {
        for c in 0..4 {
            s.vf[r][c] = rng.f();
        }
    }
    for r in 1..16 {
        s.vi[r] = rng.next() & 0xFFFF;
    }
    s.acc = [rng.f(), rng.f(), rng.f(), rng.f()];
    s.q = rng.f();
    s.p = rng.f();
    s.i = rng.f();
    s.mac = rng.next() & 0xFF;
    s.clip = rng.next() & 0xFF_FFFF;
    s.status = rng.next() & 0xFFF;
    s.top = rng.next() & 0x3FF;
    s.itop = rng.next() & 0x3FF;
    s.tpc = rng.next() & 2047;
    s
}

pub fn count() -> u64 {
    std::env::var("VU_NATIVE_FUZZ_N")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(50_000)
}

#[derive(Default)]
pub struct Tally {
    pub native: BTreeMap<u32, u64>,
    pub refused: BTreeMap<String, u64>,
    pub wrong: u64,
    pub first: Vec<String>,
}

impl Tally {
    pub fn print(&self, what: &str) {
        println!("{what}: native launches by pc {:?}, {} wrong", self.native, self.wrong);
        for (k, n) in &self.refused {
            println!("  refused: {k}: {n}");
        }
        for f in &self.first {
            println!("  WRONG {f}");
        }
    }
}

/// One launch both ways from the interpreter's current start; the interpreter's end is kept on `vu` (left
/// at the start when the gate refuses).
pub fn both(vu: &mut Vu1, img: Image, pc: u32, t: &mut Tally) {
    let (st0, mem0) = (vu.state, vu.mem.clone());
    let gate = native::covers(img, &st0, &mem0, pc);
    let (mut st, mut mem, mut kicks) = (st0, mem0.clone(), Vec::new());
    let n = native::launch(img, &mut st, &mut mem, pc, &mut kicks);
    if std::env::var_os("VU_FUZZ_TRACE").is_some() {
        eprintln!(
            "  native {n:?}: {} kicks, {} qw",
            kicks.len(),
            kicks.iter().map(|k| k.data.len()).sum::<usize>()
        );
        if n.is_err() {
            eprintln!(
                "  list after: {:?} vi {:?}",
                (340..346).map(|i| mem[i * 4]).collect::<Vec<_>>(),
                st.vi
            );
        }
    }
    // the interpreter runs what the gate passes (a refused random list can run it away for millions of
    // pairs, packets piling up); a refused launch is held to refuse natively too
    // (lane vu1pipe) a native refusal mid-launch other than a runaway (a command not native: a list the run
    // overwrote, as a count with bit 15 set sweeping memory does) is not compared: the product reruns the
    // interpreter there, and on the garbage list it dispatches the interpreter can kick gigabytes
    if gate.is_ok() && matches!(n, Err(w) if w != Refusal::Runaway) {
        *t.refused.entry(format!("mid-launch {:?}", n.unwrap_err())).or_default() += 1;
        return;
    }
    let want = if gate.is_ok() {
        vu.run_interp(pc)
    } else {
        Err(vu::VuError::BadOp { pc, low: 0, up: 0 })
    };
    match (gate, n) {
        (Err(g), Err(_)) => {
            let k = match g {
                Refusal::Handler { .. } => "Handler (any target)".to_string(),
                g => format!("{g:?}"),
            };
            *t.refused.entry(k).or_default() += 1
        }
        (Err(g), Ok(end)) => {
            // the gate's pre-scan walks the list linearly, the clip path's handlers jump the cursor back
            // (1053, 1096) or end the launch (1056, 1099) before the list's end: a refusal is
            // conservative, never a licence -- a native run it would have refused must still be the
            // interpreter's (run now, to the native code's own step bound)
            let limit = vu.step_limit;
            vu.step_limit = vu::core::MAX_STEPS;
            let want = vu.run_interp(pc);
            vu.step_limit = limit;
            *t.refused
                .entry(format!(
                    "gate refused ({}), native ran",
                    if matches!(g, Refusal::Handler { .. }) { "Handler" } else { "other" }
                ))
                .or_default() += 1;
            if let Some(d) = native::difference(&want, &vu.state, &vu.mem, end, &kicks, &st, &mem) {
                t.wrong += 1;
                if t.first.len() < 8 {
                    t.first
                        .push(format!("pc {pc}: (the gate refused) {d}\n    start {}", native::show(&st0)));
                }
            }
        }
        (Ok(()), Err(why)) => {
            // a native runaway refusal is held to the interpreter's runaway (the pairs counted exactly)
            if why == Refusal::Runaway && !matches!(want, Ok(ref w) if w.runaway) {
                t.wrong += 1;
                if t.first.len() < 8 {
                    t.first.push(format!("pc {pc}: native refused as a runaway, the interpreter ended"));
                }
            }
            *t.refused.entry(format!("mid-launch {why:?}")).or_default() += 1
        }
        (Ok(()), Ok(end)) => {
            *t.native.entry(pc).or_default() += 1;
            if let Some(d) = native::difference(&want, &vu.state, &vu.mem, end, &kicks, &st, &mem) {
                t.wrong += 1;
                if t.first.len() < 8 {
                    t.first.push(format!("pc {pc}: {d}\n    start {}", native::show(&st0)));
                }
            }
        }
    }
}

pub fn vu0_image() -> Option<Vu1> {
    let mut d = oracle::disc()?;
    let ovl = overlay::overlays_cached(&mut d, overlay::cache_dir().as_deref()).ok()?;
    let tag = ovl.ftscore.at(native::VU0_CODE, 4)?;
    let qwc = u32::from_le_bytes(tag.try_into().ok()?) & 0xFFFF;
    let mut vu = Vu1::new();
    native::load_mpg_chain(&mut vu, ovl.ftscore.at(native::VU0_CODE, 16 + qwc as usize * 16)?);
    Some(vu)
}

/// `n` VU0 launches at every stub-table entry from random starts (and the polygon's entry-2-then-4 sequence),
/// native against the interpreter. With `cov`, the interpreter's per-pair coverage is summed there.
pub fn vu0_fuzz(vu: &mut Vu1, n: u64, seed: u64, cov: Option<&mut Vec<u64>>) -> Tally {
    vu.step_limit = 100_000;
    vu.coverage = cov.as_ref().map(|_| vec![0; 2048]);
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    for k in 0..n {
        vu.state = state(&mut rng);
        // the masks callers put in w: the box test's back-face word (vf4.w), the polygon's (vf2.w)
        if rng.below(2) == 0 {
            vu.state.vf[4][3] = [0, 0xE0, rng.next() & 0xFF][rng.below(3) as usize];
            vu.state.vf[2][3] = [0, 0x3F80_0000, rng.next() & 0xFF, 0x30][rng.below(4) as usize];
        }
        // the box test from a segment that crosses the box (the face code is reached past its skips)
        if rng.below(2) == 0 {
            let r = |rng: &mut Rng| ((rng.below(2000) as f32 - 1000.0) / 100.0).to_bits();
            for c in 0..3 {
                let (a, b) = (f32::from_bits(r(&mut rng)), f32::from_bits(r(&mut rng)));
                vu.state.vf[3][c] = a.min(b).to_bits();
                vu.state.vf[4][c] = a.max(b).to_bits();
                vu.state.vf[1][c] = r(&mut rng);
                vu.state.vf[2][c] = r(&mut rng);
            }
        }
        let pc = 2 * (k as u32 % 9);
        both(vu, Image::Vu0R0001, pc, &mut t);
        // the polygon's edge loop: entry 4 runs on what entry 2 (or the last 4) left
        if pc == 2 {
            for _ in 0..rng.below(4) {
                vu.state.vf[4] = vu.state.vf[5];
                vu.state.vf[5] = [rng.f(), rng.f(), rng.f(), rng.f()];
                both(vu, Image::Vu0R0001, 4, &mut t);
            }
        }
    }
    if let (Some(c), Some(got)) = (cov, vu.coverage.take()) {
        for (a, b) in c.iter_mut().zip(got) {
            *a += b;
        }
    }
    t
}

/// The recordings' VU1 micro image (`~/.cache/socom-vu`), if any: the first snapshot or MICRO record whose
/// micro memory is r0001's image (a recording's first snapshot can precede the image's load).
pub fn vu1_image() -> Option<Vec<u32>> {
    let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache/socom-vu"))?;
    let mut fs: Vec<_> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "vu1rec"))
        .collect();
    fs.sort();
    for f in fs {
        let bytes = std::fs::read(f).ok()?;
        for r in vu::rec::Reader::new(&bytes).ok()? {
            let m = match r {
                Ok(vu::rec::Record::Snap(s)) => s.micro,
                Ok(vu::rec::Record::Micro(m)) => m,
                _ => continue,
            };
            if native::image(&m) == Ok(Image::Vu1R0001) {
                return Some(m);
            }
        }
    }
    None
}

/// A float near the clip volume (-2..2), with the patterns that bite now and then: exact zeros of either
/// sign, denormals, exponent 255, a value repeated (a vertex on a plane, a zero-length edge).
pub fn coord(rng: &mut Rng) -> u32 {
    match rng.below(24) {
        0 => 0,
        1 => 0x8000_0000,
        2 => rng.next() & 0x807F_FFFF,
        3 => rng.next() | 0x7F80_0000,
        4 => rng.f(),
        _ => ((rng.below(4001) as f32 - 2000.0) / 1000.0).to_bits(),
    }
}

/// (lane vu1clip) A clip-path batch in VU1 memory, shaped as `CVisual::VuBatchProgram`'s: the list at qw 340
/// (`kind` 0: tag 2, 76, 66 -- the triangles; 1: tag 4, 78, 66 -- the lines; their `.y` words the index after
/// the batch's command, as VuCommand writes the count, now and then another index of the list), the batch at vi01 = TOP (its GIF tag, the line
/// count at +1.x, the triangle list's offset and count at +2.xw, vertices from +4, three quadwords each),
/// the planes' bits at 27.x, their points at 30/31 and normals at 32-36, a GIF tag at 423, and the matrix
/// vf13-16. Counts are small, now and then 0 (the 16-bit wrap: tens of thousands of primitives -- a
/// runaway the native code must refuse) or large.
/// Whether the batch is bounded (its count neither wraps nor is redirected): the per-handler check's
/// snapshots are taken only then.
pub fn clip_scene(rng: &mut Rng, vu: &mut Vu1, kind: u32) -> bool {
    vu.state = state(rng);
    for r in 13..17 {
        for c in 0..4 {
            vu.state.vf[r][c] = coord(rng);
        }
    }
    // vi08 as the command before left it: the line clipper's first plane test reads it (0 skips the plane)
    if rng.below(2) == 0 {
        vu.state.vi[8] = [0, 0, 4, 32][rng.below(4) as usize];
    }
    let top = 480 + rng.below(200);
    vu.state.top = top;
    for w in vu.mem.iter_mut() {
        *w = if rng.below(8) == 0 { rng.next() } else { rng.f() };
    }
    let m = &mut vu.mem;
    let q = |k: u32| (k as usize & 1023) * 4;
    let count = |rng: &mut Rng| match rng.below(64) {
        0 => 0,
        1 => 20 + rng.below(40),
        _ => 1 + rng.below(6),
    };
    // the list
    let tags = if kind == 0 { [2, 76, 66] } else { [4, 78, 66] };
    let mut bounded = true;
    for (k, t) in tags.into_iter().enumerate() {
        m[q(340 + k as u32)] = t;
        // the cursor's reset word: now and then another of the list's commands (the batch again, the
        // continuation, the end command at 343) -- never a random index: random memory dispatched as
        // commands runs the other handlers away, kicking megabytes
        m[q(340 + k as u32) + 1] = if rng.below(32) == 0 {
            bounded = false;
            rng.below(4)
        } else {
            1
        };
    }
    m[q(343)] = 66;
    // the planes
    m[q(27)] = if rng.below(4) == 0 { rng.next() } else { rng.below(64) };
    for p in 30..37 {
        for c in 0..4 {
            m[q(p) + c] = coord(rng);
        }
    }
    // a GIF tag for 423's kick: a few registers' worth with EOP
    m[q(423)] = 0x8000 | rng.below(4);
    m[q(423) + 1] = (1 << 28) | (rng.below(3) << 26);
    // the batch
    let nvert = 1 + rng.below(24);
    let base = top + 4;
    for v in 0..nvert {
        for k in 0..3 {
            for c in 0..4 {
                m[q(base + 3 * v + k) + c] = if k == 0 && c == 3 && rng.below(2) == 0 {
                    0x3F80_0000
                } else {
                    coord(rng)
                };
            }
        }
        // a vertex now and then a copy of the one before (a degenerate edge)
        if v > 0 && rng.below(10) == 0 {
            for k in 0..12 {
                m[q(base + 3 * v) + k] = m[q(base + 3 * v - 3) + k];
            }
        }
    }
    let ntri = count(rng);
    let off = 4 + 3 * nvert + rng.below(4);
    m[q(top + 2)] = off;
    m[q(top + 2) + 3] = ntri;
    m[q(top + 1)] = count(rng) | (rng.below(2) << 15);
    // a strip of one segment wraps (vi12 = count - 1, decremented again after the segment)
    let nline = m[q(top + 1)] & 0x7FFF;
    bounded &= if kind == 0 { ntri != 0 } else { nline >= 2 };
    for t in 0..ntri.min(64) {
        let r = q(top + off + 2 * t);
        for c in 0..3 {
            m[r + c] = 3 * rng.below(nvert);
        }
        m[r + 3] = match rng.below(8) {
            0 => rng.next() & 0xFFFF,
            1 => 2,
            _ => 1 | (rng.below(2) << 1),
        };
    }
    bounded
}

/// (lane vu1clip) `n` clip-path launches ([`clip_scene`], triangles and lines alternately), each whole both
/// ways ([`both`]) and, for a fifth of the bounded ones, each handler alone ([`native::check_handlers`]);
/// with `cov`, the interpreter's per-pair coverage of those summed there.
pub fn vu1_clip_fuzz(vu: &mut Vu1, n: u64, seed: u64, mut cov: Option<&mut Vec<u64>>) -> (Tally, native::HandlerTally) {
    vu.step_limit = vu::core::MAX_STEPS;
    vu.coverage = None;
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    let mut h = native::HandlerTally::default();
    for k in 0..n {
        let bounded = clip_scene(&mut rng, vu, (k % 2) as u32);
        if std::env::var_os("VU_FUZZ_TRACE").is_some() {
            eprintln!("clip fuzz launch {k} bounded {bounded}");
        }
        let (st0, mem0) = (vu.state, vu.mem.clone());
        both(vu, Image::Vu1R0001, 873, &mut t);
        if bounded && k % 5 == 0 {
            vu.state = st0;
            vu.mem.copy_from_slice(&mem0);
            let _ = native::check_handlers(vu, 873, &mut h);
            if let Some(c) = cov.as_deref_mut() {
                vu.state = st0;
                vu.mem.copy_from_slice(&mem0);
                vu.coverage = Some(vec![0; 2048]);
                let _ = vu.run_interp(873);
                for (a, b) in c.iter_mut().zip(vu.coverage.take().unwrap()) {
                    *a += b;
                }
            }
        }
    }
    (t, h)
}

/// (lane vu1pipe) The pipeline's tags (`vu::native::vu1::pipe`), by family; the clip path's and the end
/// command mixed in by the scene.
pub const PIPE_TAGS: [u32; 31] = [
    6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 36, 38, 40, 42, 44, 46, 64, 84, 86, 88, 100, 104, 106, 108, 110, 112,
];

/// (lane vu1pipe) A pipeline batch in VU1 memory, shaped as `VuBatchProgram`'s: random memory (floats, now and
/// then raw words and small packed integers for the unpack), a list of 1-6 pipeline commands (sometimes a
/// clip-path pair) ending in 66, the batch at TOP with small counts (+1.x, +2.z, +2.w; now and then 0, which
/// wraps the 16-bit counts: a runaway both engines must agree on), triangle records with offsets into the batch,
/// the kick buffers' addresses at 329, GIF tags at 330 / 423 / 112 that end, local lights at 400 with the
/// count at the command's `.z`, and vi08/vi10 (the clipped polygon's buffer and count). For pc 0, a header:
/// flags, a matrix choice and copy counts. Returns whether every count is bounded (no wrap).
pub fn pipe_scene(rng: &mut Rng, vu: &mut Vu1, header: bool) -> bool {
    vu.state = state(rng);
    let top = 440 + rng.below(240);
    vu.state.top = top;
    for w in vu.mem.iter_mut() {
        *w = match rng.below(16) {
            0 => rng.next(),
            1 => rng.below(64) | (rng.below(2) << 31),
            2 => (rng.below(4096) as i32 - 2048) as u32,
            _ => coord(rng),
        };
    }
    let mut bounded = true;
    // a count: small, now and then 0 (the 16-bit counts wrap: unbounded)
    let count = |rng: &mut Rng, max: u32| match rng.below(96) {
        0 => 0,
        _ => 1 + rng.below(max),
    };
    let q = |k: u32| (k as usize & 1023) * 4;
    let m = &mut vu.mem;
    // GIF tags that end (NLOOP a few, EOP), so every kick has a bounded length
    for at in [330u32, 423, 112] {
        m[q(at)] = 0x8000 | rng.below(4);
        m[q(at) + 1] = (1 << 28) | (rng.below(3) << 26);
    }
    m[q(112) + 3] = rng.below(2);
    m[q(39) + 3] = rng.below(2);
    m[q(329)] = [290, 300][rng.below(2) as usize];
    m[q(329) + 1] = [290, 300][rng.below(2) as usize];
    // the batch: +1.x the line count (and flags above bit 15), +2.x the triangle records' offset, +2.z the
    // vertex count, +2.w the record count
    let nv = count(rng, 8);
    let nt = count(rng, 6);
    let nl = count(rng, 6);
    bounded &= nv != 0 && nt != 0 && nl != 0;
    // +1.x's bit 15 above the line count (rare: a count of that word, the clipped polygon's, sweeps memory)
    let flag = (rng.below(32) == 0) as u32;
    m[q(top + 1)] = nl | (flag << 15);
    let off = 4 + 3 * nv.max(2) + rng.below(4);
    m[q(top + 2)] = off;
    m[q(top + 2) + 2] = nv;
    m[q(top + 2) + 3] = nt;
    if flag != 0 {
        bounded = false;
    }
    for t in 0..nt.min(16) {
        let r = q(top + off + 2 * t);
        for c in 0..3 {
            m[r + c] = 3 * rng.below(nv.clamp(1, 8));
        }
        m[r + 3] = rng.below(4) | (rng.below(2) << 14);
        // the records' second quadword: packed normals (ITOF15)
        for c in 0..4 {
            m[r + 4 + c] = (rng.below(65536) as i32 - 32768) as u32;
        }
    }
    // local lights at 400: position and colour/range
    for l in 0..4u32 {
        for c in 0..4 {
            m[q(400 + 2 * l) + c] = ((rng.below(4001) as f32 - 2000.0) / 100.0).to_bits();
            m[q(401 + 2 * l) + c] = ((rng.below(1000) as f32) / 100.0).to_bits();
        }
    }
    // the list
    let n = 1 + rng.below(6);
    let mut k = 0u32;
    while k < n {
        let tag = match rng.below(24) {
            0 => {
                // a clip-path pair now and then (its continuation's .y back to the command after it)
                if k + 2 < n {
                    m[q(340 + k)] = 2;
                    m[q(341 + k)] = 76;
                    m[q(341 + k) + 1] = k + 1;
                    k += 2;
                    continue;
                }
                66
            }
            _ => PIPE_TAGS[rng.below(PIPE_TAGS.len() as u32) as usize],
        };
        m[q(340 + k)] = tag;
        let lights = count(rng, 3); // tag 32's light count (the others ignore .z)
        bounded &= lights != 0;
        m[q(340 + k) + 2] = lights;
        k += 1;
    }
    m[q(340 + n)] = 66;
    // the clipped polygon's buffer and count, and the line clipper's
    vu.state.vi[8] = [40, 76, 150][rng.below(3) as usize];
    vu.state.vi[10] = count(rng, 8);
    bounded &= vu.state.vi[10] != 0;
    if header {
        let (a, b) = (count(rng, 6), count(rng, 6));
        let m = &mut vu.mem;
        m[q(top)] = rng.below(2);
        m[q(top) + 1] = a;
        m[q(top) + 2] = b;
        m[q(top) + 3] = rng.below(16);
    }
    bounded
}

/// (lane vu1pipe) `n` pipeline launches ([`pipe_scene`]; a quarter of them headers at pc 0), each whole both
/// ways ([`both`]) and, for the bounded ones at 873, a third of them handler by handler
/// ([`native::check_handlers`]); with `cov`, the interpreter's per-pair coverage of those summed there.
pub fn vu1_pipe_fuzz(vu: &mut Vu1, n: u64, seed: u64, mut cov: Option<&mut Vec<u64>>) -> (Tally, native::HandlerTally) {
    vu.step_limit = vu::core::MAX_STEPS;
    vu.coverage = None;
    let mut rng = Rng(seed);
    let mut t = Tally::default();
    let mut h = native::HandlerTally::default();
    for k in 0..n {
        let header = k % 4 == 0;
        let bounded = pipe_scene(&mut rng, vu, header);
        let pc = if header { 0 } else { 873 };
        if std::env::var_os("VU_FUZZ_TRACE").is_some() {
            let list: Vec<u32> = (0..8).map(|i| vu.mem[(340 + i) * 4] & 0xFFFF).collect();
            eprintln!("pipe fuzz launch {k} pc {pc} bounded {bounded} list {list:?}");
        }
        let (st0, mem0) = (vu.state, vu.mem.clone());
        let n0 = t.native.values().sum::<u64>();
        both(vu, Image::Vu1R0001, pc, &mut t);
        // only launches that ran whole natively go on (a refused one's list can be garbage: stepped with a
        // snapshot at every command, a runaway of it holds gigabytes)
        let whole = t.native.values().sum::<u64>() > n0;
        if whole && (bounded || header) && k % 3 == 0 {
            if !header {
                vu.state = st0;
                vu.mem.copy_from_slice(&mem0);
                let _ = native::check_handlers(vu, 873, &mut h);
            }
            if let Some(c) = cov.as_deref_mut() {
                vu.state = st0;
                vu.mem.copy_from_slice(&mem0);
                vu.coverage = Some(vec![0; 2048]);
                let _ = vu.run_interp(pc);
                for (a, b) in c.iter_mut().zip(vu.coverage.take().unwrap()) {
                    *a += b;
                }
            }
        }
    }
    (t, h)
}
