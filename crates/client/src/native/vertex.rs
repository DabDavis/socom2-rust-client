//! (lane r1, R1d) A geometry batch's vertices and triangle kicks computed on the CPU as VU1's common pipeline
//! computes them, in its own arithmetic (`vu::float::hw` under its MXCSR: round toward zero, FTZ/DAZ), so the
//! result is held to VU1's own kicks bit for bit before any of it moves to the GPU.
//!
//! The no-clip list it takes (`Frame::batch_program`, flavour not 0): 104/112 (the unpack: [`super::mesh`]),
//! [6], [100], 8, [16], [84, [32], 24], 40. Per vertex (tag 8, `pipe::project`): p' = (vf01-04: the header's w2screen x m2w) times
//! (pos, 1) -- `mul`, `madd`, `madd`, `madd` by vf00.w -- Q = 1/p'.w; the projected buffer's three quadwords
//! (S, T, Q, p'.w) = (u, v, 1) x Q with w p'.w, the colour as converted, (x, y, z) x Q with F vf00.w + 254 = 255. Tag 6 (the
//! back-face test): per triangle record, (eye - first vertex) x the face normal summed into w through ACC (x,
//! then y, then z), flag bit 0 set when that sum is not negative, bits 1-14 kept. Tag 40 (`kick_triangles`):
//! each record with bit 0 and (bit 1 or 39.w) kicked behind the batch's GIF tag with NLOOP 3 + EOP: per vertex
//! its ST quadword, FTOI0 of (0.5, 0.5, 0.5, 0) + colour x (38.xyz, 327.w), FTOI4 of its XYZF.
//!
//! Tag 16 (the fog, `pipe::fog`): F = clamp(p'.w x 29.w + 28.w, 0, 255) x clamp((pos - 28.xyz) . 29.xyz, 0,
//! 1) at the XYZF's w -- the products summed through ACC (x, y, z), a dot, not a squared length.
//!
//! Tag 84 (`pipe::colour`): qw 327 into every vertex's colour. Tag 24 (`pipe::lit`): the vertex colour times
//! (the normal through the light directions, MAX'd with 0, through the light colours x 27.y and the ambient x
//! 27.z, plus the output colour).
//!
//! Tag 32 (`pipe::local_lights`): per local light and vertex, the colour plus the light's colour x min(max(d .
//! n, 0) x ERLENG(d), 1) x clamp((range - |d|^2) x scale, 0, 1).
//!
//! Every other command (tints, the clip path, the map passes) is refused by name
//! ([`Refusal`]): written next, each held the same way.

use super::mesh::{Batch, Kind};
use vu::float::hw;

const ONE: u32 = 0x3F80_0000;
const F254: u32 = 0x437E_0000;

/// What a batch's draw reads of VU1 besides the batch: the header's registers and memory.
#[derive(Clone, Debug)]
pub struct Obj {
    /// vf01-04: w2screen x m2w (the header's)
    pub m: [[u32; 4]; 4],
    /// qw 30: the eye in model space (the first clip point)
    pub eye: [u32; 4],
    /// qw 38: the lens (xyz) and the colour's bias (w, 0.5)
    pub lens: [u32; 4],
    /// qw 39.w: draw every triangle (not only bit 1's)
    pub all: u32,
    /// qw 327: the added colour (xyz) and the opacity (w)
    pub add: [u32; 4],
    /// qw 28 / 29: the fog's eye (xyz) and offset (w), its axis scale (xyz) and slope (w)
    pub fog_e: [u32; 4],
    pub fog_k: [u32; 4],
    /// vf05-07: the light directions times m2w; vf09-12: the light colours and the ambient (the header's)
    pub ldir: [[u32; 4]; 3],
    pub lcol: [[u32; 4]; 4],
    /// qw 27: the clip word, the light scale (y), the ambient's (z)
    pub q27: [u32; 4],
    /// qw 400 on: the local lights (two quadwords each: position and range, colour and falloff scale)
    pub lights: Vec<[u32; 4]>,
}

impl Obj {
    /// From VU1 as a batch's launch finds it.
    pub fn from_vu(vf: &[[u32; 4]; 32], mem: &[u32]) -> Obj {
        let q = |a: usize| [mem[a * 4], mem[a * 4 + 1], mem[a * 4 + 2], mem[a * 4 + 3]];
        Obj {
            m: [vf[1], vf[2], vf[3], vf[4]],
            eye: q(30),
            lens: q(38),
            all: q(39)[3],
            add: q(327),
            fog_e: q(28),
            fog_k: q(29),
            ldir: [vf[5], vf[6], vf[7]],
            lcol: [vf[9], vf[10], vf[11], vf[12]],
            q27: q(27),
            lights: (400..464).map(q).collect(),
        }
    }
}

/// One triangle as tag 40 kicks it: the GIF tag, then three vertices' ST, RGBA and XYZF quadwords.
pub type Kick = [[u32; 4]; 10];

/// Why a batch is not computed here (yet).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refusal {
    /// a command not written here
    Tag(u32),
    /// not a triangle batch
    Lines,
}

fn bc(v: [u32; 4], k: usize) -> [u32; 4] {
    [v[k]; 4]
}

/// VU1's MAX/MINI on one lane: the floats compared as sign-magnitude integers.
fn key(x: u32) -> i64 {
    if x >> 31 != 0 { -((x & 0x7FFF_FFFF) as i64) } else { x as i64 }
}
fn vmax(a: u32, b: u32) -> u32 {
    if key(a) >= key(b) { a } else { b }
}
fn vmin(a: u32, b: u32) -> u32 {
    if key(a) <= key(b) { a } else { b }
}

/// The batch's triangle kicks for its command list `list` (as at qw 340, to its 66), and whether the list
/// went on past them into the map passes (114-120, 48-62: R3's) -- the kicks are then the main pass's only.
pub fn kicks(b: &Batch, list: &[[u32; 4]], o: &Obj) -> Result<(Vec<Kick>, bool), Refusal> {
    if b.kind != Kind::Tris {
        return Err(Refusal::Lines);
    }
    let args: Vec<[u32; 4]> = list.to_vec();
    let list: Vec<u32> = list.iter().map(|c| c[0] & 0xFFFF).collect();
    let mut it = list.iter().copied().enumerate().map(|(i, t)| (t, args[i])).peekable();
    match it.next() {
        Some((104 | 112, _)) => {}
        Some((t, _)) => return Err(Refusal::Tag(t)),
        None => return Ok((vec![], false)),
    }
    let _rtz = hw::Rtz::new();
    let pos = |i: usize| {
        let v = &b.verts[i];
        [v.pos[0].to_bits(), v.pos[1].to_bits(), v.pos[2].to_bits(), v.normal[0].to_bits()]
    };
    let mut flags: Vec<u32> = b.tris.iter().map(|t| t.flags).collect();
    // the projected buffer: per vertex (ST/Q, colour, XYZF)
    let mut out: Vec<[[u32; 4]; 3]> = vec![];
    let mut kicks = vec![];
    for (t, arg) in it {
        match t {
            6 => {
                for (k, tri) in b.tris.iter().enumerate() {
                    let d = hw::sub4(o.eye, pos(tri.v[0] as usize));
                    let n = tri.normal.map(f32::to_bits);
                    let m = hw::mul4(d, n);
                    let v0 = [0, 0, 0, ONE];
                    let a = hw::mul4(v0, bc(m, 0));
                    let a = hw::madd4(a, v0, bc(m, 1));
                    let r = hw::madd4(a, v0, bc(m, 2));
                    let neg = r[3] >> 31 != 0;
                    flags[k] = (flags[k] & 32766) | (!neg) as u32;
                }
            }
            100 => {}
            84 => {
                // the colour fill (pipe::colour, 189-199): qw 327 into every vertex's colour
                for q in out.iter_mut() {
                    q[1] = o.add;
                }
            }
            32 => {
                // the local lights (pipe::local_lights, 562-633): the count the command's .z; per light (qw 400 +
                // 2k: position and range, colour and falloff scale) and per vertex, the colour plus the light's
                // colour x min(max(d . n, 0) x ERLENG(d), 1) x clamp((range - |d|^2) x scale, 0, 1), d the light
                // less the vertex
                let n = (arg[2] & 0xFFFF) as usize;
                let v0 = [0, 0, 0, ONE];
                let dot = |v: [u32; 4]| {
                    let a = hw::mul4(v0, bc(v, 0));
                    let a = hw::madd4(a, v0, bc(v, 1));
                    hw::madd4(a, v0, bc(v, 2))[3]
                };
                for l in 0..n {
                    let (lp, lc) = (*o.lights.get(2 * l).ok_or(Refusal::Tag(32))?, *o.lights.get(2 * l + 1).ok_or(Refusal::Tag(32))?);
                    for (i, q) in out.iter_mut().enumerate() {
                        let v = &b.verts[i];
                        let p = pos(i);
                        let d = hw::sub4(lp, p);
                        let nv = [hw::add(0, p[3]), v.normal[1].to_bits(), v.normal[2].to_bits(), 0];
                        let (s0, s1, s2) = (hw::mul(d[0], d[0]), hw::mul(d[1], d[1]), hw::mul(d[2], d[2]));
                        let inv = hw::div(ONE, hw::sqrt(hw::add(hw::add(s1, s0), s2)));
                        let len2 = dot(hw::mul4(d, d));
                        let dt = vmax(dot(hw::mul4(d, nv)), 0);
                        let f = vmin(vmax(hw::mul(hw::sub(lp[3], len2), lc[3]), 0), ONE);
                        let g = vmin(hw::mul(dt, inv), ONE);
                        let h = hw::mul(g, f);
                        let c = hw::mul4(lc, [h; 4]);
                        let sum = hw::add4(c, q[1]);
                        q[1] = [sum[0], sum[1], sum[2], q[1][3]];
                    }
                }
            }
            24 => {
                // the lighting (pipe::lit, 652-693): the normal (pos.w, uv.z, uv.w) through vf05-07, MAX'd with
                // 0 (xyz); through vf09-11 x 27.y and vf12 x 27.z (ACC's w zeroed), plus the output colour, times
                // the vertex's own colour
                let l = o.q27;
                let m = [
                    hw::mul4(o.lcol[0], bc(l, 1)),
                    hw::mul4(o.lcol[1], bc(l, 1)),
                    hw::mul4(o.lcol[2], bc(l, 1)),
                    hw::mul4(o.lcol[3], bc(l, 2)),
                ];
                for (i, q) in out.iter_mut().enumerate() {
                    let v = &b.verts[i];
                    let (a, bq) = (pos(i), [v.uv[0].to_bits(), v.uv[1].to_bits(), v.normal[1].to_bits(), v.normal[2].to_bits()]);
                    let acc = hw::mul4(o.ldir[0], bc(a, 3));
                    let acc = hw::madd4(acc, o.ldir[1], bc(bq, 2));
                    let mut n = hw::madd4(acc, o.ldir[2], bc(bq, 3));
                    for k in 0..3 {
                        n[k] = vmax(n[k], 0);
                    }
                    let a = hw::mul4(m[0], bc(n, 0));
                    let a = hw::madd4(a, m[1], bc(n, 1));
                    let a = hw::madd4(a, m[2], bc(n, 2));
                    let a3 = hw::madd4(a, m[3], [ONE; 4]);
                    let acc = [a3[0], a3[1], a3[2], hw::mul(ONE, 0)];
                    let t = hw::madd4(acc, q[1], [ONE; 4]);
                    q[1] = hw::mul4(v.color.map(f32::to_bits), t);
                }
            }
            16 => {
                // the fog (pipe::fog, 501-544): t = clamp(p'.w x 29.w + 28.w, 0, 255), s = clamp((pos - 28) . 29,
                // 0, 1) (the products summed through ACC's w: x, y, z), F = t x s at the XYZF's w
                let (e, k) = (o.fog_e, o.fog_k);
                let v0 = [0, 0, 0, ONE];
                for (i, q) in out.iter_mut().enumerate() {
                    let d = hw::sub4(pos(i), e);
                    let t = hw::add(hw::mul(q[0][3], k[3]), e[3]);
                    let t = vmax(vmin(t, 0x437F_0000), 0);
                    let m = hw::mul4(d, k);
                    let a = hw::mul4(v0, bc(m, 0));
                    let a = hw::madd4(a, v0, bc(m, 1));
                    let l = hw::madd4(a, v0, bc(m, 2))[3];
                    let l = vmax(vmin(l, ONE), 0);
                    q[2][3] = hw::mul(t, l);
                }
            }
            8 => {
                out = (0..b.verts.len())
                    .map(|i| {
                        let p = pos(i);
                        let m = &o.m;
                        let a = hw::mul4(m[0], bc(p, 0));
                        let a = hw::madd4(a, m[1], bc(p, 1));
                        let a = hw::madd4(a, m[2], bc(p, 2));
                        let r = hw::madd4(a, m[3], [ONE; 4]);
                        let q = hw::div(ONE, r[3]);
                        let v = &b.verts[i];
                        let st = hw::mul4([v.uv[0].to_bits(), v.uv[1].to_bits(), ONE, 0], [q; 4]);
                        let xyz = hw::mul4(r, [q; 4]);
                        [
                            [st[0], st[1], st[2], hw::mul(ONE, r[3])],
                            v.color.map(f32::to_bits),
                            // 457 addi.w vf26, vf00, i: vf00.w (1) + I (254)
                            [xyz[0], xyz[1], xyz[2], hw::add(ONE, F254)],
                        ]
                    })
                    .collect();
            }
            40 => {
                let half = hw::add(0, o.lens[3]);
                let acc = [half, half, half, hw::sub(ONE, ONE)];
                let scale = [o.lens[0], o.lens[1], o.lens[2], o.add[3]];
                let mut gif = b.gif;
                gif[0] = 32771;
                for (k, tri) in b.tris.iter().enumerate() {
                    let f = flags[k];
                    if f & 1 == 0 || (f & 2 == 0 && o.all & 0xFFFF == 0) {
                        continue;
                    }
                    let mut kq: Kick = [[0; 4]; 10];
                    kq[0] = gif;
                    for (j, &v) in tri.v.iter().enumerate() {
                        let p = out.get(v as usize).ok_or(Refusal::Tag(8))?;
                        kq[1 + 3 * j] = p[0];
                        kq[2 + 3 * j] = hw::ftoi4(hw::madd4(acc, p[1], scale), 0);
                        kq[3 + 3 * j] = hw::ftoi4(p[2], 4);
                    }
                    kicks.push(kq);
                }
            }
            // the map passes: after the main pass's triangles (R3's)
            114 | 116 | 48..=62 | 118 | 120 if !kicks.is_empty() || out.len() == b.verts.len() => return Ok((kicks, true)),
            t => return Err(Refusal::Tag(t)),
        }
    }
    Ok((kicks, false))
}

/// `NATIVE_VTX=1`: the pipeline runs the batches this computes here instead of on VU1 (`ToGs::skip_launch`).
pub fn on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("NATIVE_VTX").is_some_and(|v| v != "0"))
}

/// (`NATIVE_VERTEX_CHECK=1`) Each batch launch's triangle kicks computed here (from VU1 as the launch finds it)
/// against the kicks VU1 made from tag 40's buffers (290/300), word for word.
pub mod check {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct St {
        pending: Option<(Result<(Vec<Kick>, bool), Refusal>, Vec<[u32; 4]>)>,
        batches: u64,
        equal: u64,
        partial: u64,
        tris: u64,
        differ: u64,
        refused: std::collections::BTreeMap<Refusal, u64>,
        first: Option<String>,
    }
    static ST: Mutex<Option<St>> = Mutex::new(None);

    pub fn on() -> bool {
        static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *V.get_or_init(|| std::env::var_os("NATIVE_VERTEX_CHECK").is_some_and(|v| v != "0"))
    }

    pub fn before(vu: &vu::Vu1, pc: u32) {
        if pc != 873 {
            return;
        }
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let q = |a: usize| [vu.mem[a * 4], vu.mem[a * 4 + 1], vu.mem[a * 4 + 2], vu.mem[a * 4 + 3]];
        let list: Vec<[u32; 4]> = (340..372).map(q).take_while(|c| c[0] & 0xFFFF != 66).collect();
        let Ok(b) = super::super::mesh::batch_at(&vu.mem, vu.state.top) else { return };
        s.pending = Some((kicks(&b, &list, &Obj::from_vu(&vu.state.vf, &vu.mem)), list));
    }

    /// After the launch: its kicks (address, quadwords).
    pub fn after(k: &[(u32, Vec<[u32; 4]>)]) {
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let Some((p, list)) = s.pending.take() else { return };
        s.batches += 1;
        match p {
            Err(r) => *s.refused.entry(r).or_default() += 1,
            Ok((ours, part)) => {
                let mut theirs: Vec<&Vec<[u32; 4]>> = k.iter().filter(|(a, _)| *a == 290 || *a == 300).map(|(_, d)| d).collect();
                if part {
                    // the main pass: VU1's first kicks (the passes' redraws come after)
                    theirs.truncate(ours.len());
                }
                let same = ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(a, b)| a.as_slice() == b.as_slice());
                if same {
                    s.equal += 1;
                    s.partial += part as u64;
                    s.tris += ours.len() as u64;
                } else {
                    s.differ += 1;
                    if s.first.is_none() {
                        let i = ours.iter().zip(&theirs).position(|(a, b)| a.as_slice() != b.as_slice());
                        s.first = Some(format!(
                            "batch {} (list {:?}): {} triangles here, {} VU1's; first differing {:?}: here {:08x?}, VU1 {:08x?}",
                            s.batches,
                            list.iter().map(|c| c[0] & 0xFFFF).collect::<Vec<_>>(),
                            ours.len(),
                            theirs.len(),
                            i,
                            i.map(|i| ours[i]),
                            i.map(|i| theirs[i].clone())
                        ));
                    }
                }
            }
        }
    }

    pub fn report() {
        if !on() {
            return;
        }
        let g = ST.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        eprintln!(
            "[native] vertex check: {} batches; {} computed and equal ({} of them the main pass before map passes; {} triangles), {} differ; refused {:?}",
            s.batches, s.equal, s.partial, s.tris, s.differ, s.refused
        );
        if let Some(f) = &s.first {
            eprintln!("[native]   first difference: {f}");
        }
    }
}

// ---- (lane r1, R1d step 3) the GPU's draw ------------------------------------------------------------

/// `NATIVE_GPU=1`: the batches [`gpu_draw`] takes are drawn by the native renderer's vertex shader (render's
/// `vs_native`), not VU1.
pub fn gpu_on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("NATIVE_GPU").is_some_and(|v| v != "0"))
}

/// Whether a native renderer is yet to be sent the vertex data of batch `key` (once per key for the run: the
/// renderer keeps what it is sent).
pub fn first_send(key: u64) -> bool {
    static SENT: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);
    SENT.lock().unwrap().get_or_insert_with(Default::default).insert(key)
}

/// The words each triangle vertex carries to `vs_native` (render's layout): the vertex's position quadword (w
/// the normal's x) and UV quadword (zw the normal's y, z) as the unpack converted them, its colour, the face's
/// normal, the face's first vertex's position quadword, the record's flag word.
pub const VERT_WORDS: usize = 21;

/// The per-draw quadwords `vs_native` reads (`obj`): 0-3 vf01-04, 4 the eye (30), 5 the lens (38), 6 qw 327, 7/8
/// the fog (28/29), 9-11 vf05-07, 12-15 vf09-12, 16 qw 27, 17 (tags, lights, 39.w, homogeneous), 18.. the lights.
pub const OBJ_QWS: usize = 18 + 2 * MAX_LIGHTS;
pub const MAX_LIGHTS: usize = 16;
/// `obj[17].x`'s bits: which commands the list runs.
pub const T_BACK: u32 = 1;
pub const T_FOG: u32 = 2;
pub const T_FILL: u32 = 4;
pub const T_LIT: u32 = 8;
pub const T_LOCAL: u32 = 16;

/// The raw quadwords of a batch at `top` hashed (its header, vertices and triangle records: all its decode reads)
/// with the list's first entry: the key a native renderer caches the batch's vertex data under.
pub fn raw_key(mem: &[u32], top: u32, first: u32) -> Option<u64> {
    let q = |a: u32| (a % 1024) as usize * 4;
    let h = &mem[q(top + 2)..q(top + 2) + 4];
    let (tri_ofs, ntris) = (h[0] & 0xFFFF, h[3] & 0xFFFF);
    let end = tri_ofs.checked_add(2 * ntris)?;
    if end > 1024 {
        return None;
    }
    let mut k: u64 = 0xcbf2_9ce4_8422_2325 ^ first as u64;
    for a in 0..end {
        for w in &mem[q(top + a)..q(top + a) + 4] {
            k = (k ^ *w as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    Some(k)
}

/// The kicks a list makes before its triangles, in order -- tag 10's of the clipped polygon's GIF tag (423), tag
/// 100's re-kick of the select (330) -- as VU1 makes them (`native::state`'s model, held there).
pub fn pre_kicks(list: &[[u32; 4]], mem: &[u32]) -> Vec<Vec<[u32; 4]>> {
    let mut out = vec![];
    for c in list {
        let at = match c[0] & 0xFFFF {
            40 | 42 | 44 | 64 => break,
            10 => 423,
            100 => 330,
            _ => continue,
        };
        let n = vu::kick_length(mem, at);
        out.push((0..n).map(|i| {
            let a = ((at + i) % 1024) as usize * 4;
            [mem[a], mem[a + 1], mem[a + 2], mem[a + 3]]
        }).collect());
    }
    out
}

/// A batch's GPU draw: the commands its list runs, as `obj[17]` names them, and the per-draw words. `Err`: a
/// list the vertex shader does not take (the map passes, tints, line batches...): VU1 runs it.
pub fn gpu_obj(b: &Batch, list: &[[u32; 4]], o: &Obj) -> Result<Vec<[u32; 4]>, Refusal> {
    if b.kind != Kind::Tris {
        return Err(Refusal::Lines);
    }
    let (mut tags, mut nl, mut homog, mut drawn) = (0u32, 0usize, false, false);
    for (i, c) in list.iter().enumerate() {
        let t = c[0] & 0xFFFF;
        match t {
            104 | 112 if i == 0 => {}
            6 => tags |= T_BACK,
            100 | 8 => {}
            2 | 10 | 76 => homog = true,
            16 | 18 => tags |= T_FOG,
            84 | 86 => tags |= T_FILL,
            24 | 26 => tags |= T_LIT,
            32 | 34 => {
                tags |= T_LOCAL;
                nl = (c[2] & 0xFFFF) as usize;
                if nl > MAX_LIGHTS {
                    return Err(Refusal::Tag(t));
                }
            }
            40 | 42 => drawn = true,
            t => return Err(Refusal::Tag(t)),
        }
    }
    if !drawn {
        return Err(Refusal::Tag(0));
    }
    // the clip path stays on VU1 (exact) unless R1_CLIPGPU=1: VU1 clips, then projects the new vertices and
    // computes their fog, colour and ST; the GPU would interpolate values computed at vertices behind the camera
    // (w <= 0: Q, fog and ST meaningless) -- M62's landmark slabs drawn unfogged, MP10/MP11/MP64/M52 off. Experimental
    // until the vertex stage clips at the near plane itself.
    if homog && !std::env::var_os("R1_CLIPGPU").is_some_and(|v| v != "0") {
        return Err(Refusal::Tag(2));
    }
    let mut v = vec![[0u32; 4]; OBJ_QWS];
    v[0..4].copy_from_slice(&o.m);
    v[4] = o.eye;
    v[5] = o.lens;
    v[6] = o.add;
    v[7] = o.fog_e;
    v[8] = o.fog_k;
    v[9..12].copy_from_slice(&o.ldir);
    v[12..16].copy_from_slice(&o.lcol);
    v[16] = o.q27;
    v[17] = [tags, nl as u32, o.all & 0xFFFF, homog as u32];
    for k in 0..2 * nl {
        v[18 + k] = o.lights[k];
    }
    Ok(v)
}

/// A batch's triangle-vertex words ([`VERT_WORDS`] a vertex, three a triangle, in record order).
pub fn gpu_verts(b: &Batch) -> Vec<u32> {
    let mut out = Vec::with_capacity(b.tris.len() * 3 * VERT_WORDS);
    let pq = |i: usize| {
        let v = &b.verts[i];
        [v.pos[0].to_bits(), v.pos[1].to_bits(), v.pos[2].to_bits(), v.normal[0].to_bits()]
    };
    for t in &b.tris {
        let p0 = pq(t.v[0] as usize);
        for &k in &t.v {
            let v = &b.verts[k as usize];
            out.extend(pq(k as usize));
            out.extend([v.uv[0].to_bits(), v.uv[1].to_bits(), v.normal[1].to_bits(), v.normal[2].to_bits()]);
            out.extend(v.color.map(f32::to_bits));
            out.extend(t.normal.map(f32::to_bits));
            out.extend(p0);
            out.push(t.flags);
        }
    }
    out
}
