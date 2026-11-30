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
    /// qw 30-36: the clip planes' points (30 the eye, 31) and normals (32-36), in model space
    pub clip: [[u32; 4]; 7],
    /// (lane lines) vi08 as the launch finds it: the line clipper's first plane test reads it (`clip_line`)
    pub vi8: u32,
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
            clip: std::array::from_fn(|k| q(30 + k)),
            vi8: 0,
        }
    }
    /// From VU1 as a batch's launch finds it, vi08 included.
    pub fn from_vu1(vu: &vu::Vu1) -> Obj {
        Obj { vi8: vu.state.vi[8], ..Obj::from_vu(&vu.state.vf, &vu.mem) }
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

type Q4 = [u32; 4];
/// A vertex as VU1 holds it after the unpack: its position quadword (w the normal's x), UV quadword (zw the
/// normal's y, z) and colour quadword.
pub type VQ = [Q4; 3];
/// A vertex as the projection leaves it: (S, T, Q, p'.w), the colour, (X, Y, Z, F).
type Out = [Q4; 3];
const V0: Q4 = [0, 0, 0, ONE];

/// `mulax/madday/maddz.w` by vf00: the three lanes summed into w, as the pairs make it.
fn sum3(m: Q4) -> u32 {
    let a = hw::mul4(V0, bc(m, 0));
    let a = hw::madd4(a, V0, bc(m, 1));
    hw::madd4(a, V0, bc(m, 2))[3]
}

/// Tag 8/10 (`pipe::project`).
fn project(o: &Obj, v: &VQ) -> Out {
    let (p, u) = (v[0], v[1]);
    let m = &o.m;
    let a = hw::mul4(m[0], bc(p, 0));
    let a = hw::madd4(a, m[1], bc(p, 1));
    let a = hw::madd4(a, m[2], bc(p, 2));
    let r = hw::madd4(a, m[3], [ONE; 4]);
    let q = hw::div(ONE, r[3]);
    let st = hw::mul4([u[0], u[1], ONE, 0], [q; 4]);
    let xyz = hw::mul4(r, [q; 4]);
    // 457 addi.w vf26, vf00, i: vf00.w (1) + I (254)
    [[st[0], st[1], st[2], hw::mul(ONE, r[3])], v[2], [xyz[0], xyz[1], xyz[2], hw::add(ONE, F254)]]
}

/// Tag 16/18 (`pipe::fog`): F = clamp(p'.w x 29.w + 28.w, 0, 255) x clamp((pos - 28) . 29, 0, 1).
fn fog(o: &Obj, v: &VQ, q: &mut Out) {
    let (e, k) = (o.fog_e, o.fog_k);
    let d = hw::sub4(v[0], e);
    let t = hw::add(hw::mul(q[0][3], k[3]), e[3]);
    let t = vmax(vmin(t, 0x437F_0000), 0);
    let l = vmax(vmin(sum3(hw::mul4(d, k)), ONE), 0);
    q[2][3] = hw::mul(t, l);
}

/// Tag 32/34 (`pipe::local_lights`): `n` lights from qw 400.
fn local(o: &Obj, v: &VQ, n: usize, q: &mut Out) -> Result<(), Refusal> {
    for l in 0..n {
        let (lp, lc) = (*o.lights.get(2 * l).ok_or(Refusal::Tag(32))?, *o.lights.get(2 * l + 1).ok_or(Refusal::Tag(32))?);
        let p = v[0];
        let d = hw::sub4(lp, p);
        let nv = [hw::add(0, p[3]), v[1][2], v[1][3], 0];
        let (s0, s1, s2) = (hw::mul(d[0], d[0]), hw::mul(d[1], d[1]), hw::mul(d[2], d[2]));
        let inv = hw::div(ONE, hw::sqrt(hw::add(hw::add(s1, s0), s2)));
        let len2 = sum3(hw::mul4(d, d));
        let dt = vmax(sum3(hw::mul4(d, nv)), 0);
        let f = vmin(vmax(hw::mul(hw::sub(lp[3], len2), lc[3]), 0), ONE);
        let g = vmin(hw::mul(dt, inv), ONE);
        let c = hw::mul4(lc, [hw::mul(g, f); 4]);
        let sum = hw::add4(c, q[1]);
        q[1] = [sum[0], sum[1], sum[2], q[1][3]];
    }
    Ok(())
}

/// Tag 24/26 (`pipe::lit`).
fn lit(o: &Obj, v: &VQ, q: &mut Out) {
    let l = o.q27;
    let m = [
        hw::mul4(o.lcol[0], bc(l, 1)),
        hw::mul4(o.lcol[1], bc(l, 1)),
        hw::mul4(o.lcol[2], bc(l, 1)),
        hw::mul4(o.lcol[3], bc(l, 2)),
    ];
    let acc = hw::mul4(o.ldir[0], bc(v[0], 3));
    let acc = hw::madd4(acc, o.ldir[1], bc(v[1], 2));
    let mut n = hw::madd4(acc, o.ldir[2], bc(v[1], 3));
    for k in 0..3 {
        n[k] = vmax(n[k], 0);
    }
    let a = hw::mul4(m[0], bc(n, 0));
    let a = hw::madd4(a, m[1], bc(n, 1));
    let a = hw::madd4(a, m[2], bc(n, 2));
    let a3 = hw::madd4(a, m[3], [ONE; 4]);
    let acc = [a3[0], a3[1], a3[2], hw::mul(ONE, 0)];
    let t = hw::madd4(acc, q[1], [ONE; 4]);
    q[1] = hw::mul4(v[2], t);
}

/// Tag 6 (`pipe::tag6`): the record's flags with bit 0 the back-face test's.
fn backface(o: &Obj, p0: Q4, n: Q4, flags: u32) -> u32 {
    let r = sum3(hw::mul4(hw::sub4(o.eye, p0), n));
    (flags & 32766) | (r >> 31 == 0) as u32
}

/// (`clip::clip_triangle`, 1731-1956) A triangle clipped by the five model-space planes (plane 1: point qw 31,
/// normal 32; planes 2-5: point 30 -- the eye -- normals 33-36), each in Sutherland-Hodgman order through the
/// edge clipper as VU1 runs it: the edge (previous -> next), the previous vertex copied (`+ vf00.x`), the
/// distances `(p - point) x normal` summed (the next's then `+ 0`), out: both inside the previous; previous inside
/// and next outside the previous and the crossing `(next - prev) x q + prev`, q = d_prev / (d_prev - d_next);
/// previous outside and next inside the crossing `(prev - next) x q + next`, q = d_next / (d_next - d_prev).
/// Every plane is clipped (the branches read a buffer address, never 0). The polygon left (empty: none).
pub fn clip(o: &Obj, tri: [VQ; 3]) -> Vec<VQ> {
    clip_at(o, tri).0
}

/// [`clip`], and vi08 as the clipper leaves it (`clip::clip_triangle`): its output buffers alternate 76, 40, 76,
/// 40, 76 plane by plane, and it returns with vi08 the last plane's output -- 76 for a polygon that survives
/// or empties at plane 1, 3 or 5, 40 for one that empties at plane 2 or 4.
pub fn clip_at(o: &Obj, tri: [VQ; 3]) -> (Vec<VQ>, u32) {
    let x0 = [0u32; 4];
    let planes: [(Q4, Q4); 5] = [(o.clip[1], o.clip[2]), (o.clip[0], o.clip[3]), (o.clip[0], o.clip[4]), (o.clip[0], o.clip[5]), (o.clip[0], o.clip[6])];
    let mut poly: Vec<VQ> = tri.to_vec();
    for (k, (pt, nrm)) in planes.into_iter().enumerate() {
        if poly.is_empty() {
            return (poly, if k % 2 == 1 { 76 } else { 40 });
        }
        let dist = |p: Q4| {
            let mut u = hw::sub4(p, pt);
            let m = hw::mul4(u, nrm);
            u[0] = m[0];
            u[1] = m[1];
            u[2] = m[2];
            sum3(u)
        };
        let mut out = Vec::with_capacity(poly.len() + 2);
        let n = poly.len();
        for i in 0..n {
            let prev: VQ = [hw::add4(poly[i][0], x0), hw::add4(poly[i][1], x0), hw::add4(poly[i][2], x0)];
            let next = poly[(i + 1) % n];
            let dn = hw::add(0, dist(next[0]));
            let dp = dist(prev[0]);
            let (pin, nin) = (dp >> 31 == 0, dn >> 31 == 0);
            match (pin, nin) {
                (true, true) => out.push(prev),
                (false, false) => {}
                (false, true) => {
                    let q = hw::div(dn, hw::sub(dn, dp));
                    out.push(std::array::from_fn(|k| hw::add4(hw::mul4(hw::sub4(prev[k], next[k]), [q; 4]), next[k])));
                }
                (true, false) => {
                    let q = hw::div(dp, hw::sub(dp, dn));
                    out.push(prev);
                    out.push(std::array::from_fn(|k| hw::add4(hw::mul4(hw::sub4(next[k], prev[k]), [q; 4]), prev[k])));
                }
            }
        }
        poly = out;
    }
    // (emptied at plane 5, or survived: plane 5's output, 76)
    (poly, 76)
}

/// (lane lines) One plane of the line clipper (`clip::segment`, 1510-1567) on the segment `f` (first, VU1's
/// vf17-19) to `s` (second, vf21-23), three quadwords a vertex: the distances `(p - point) x normal` summed
/// through ACC's w (the second's then `+ 0` into z), the outside ends by their signs (z's and w's MAC bits);
/// both inside kept, both outside gone (false), across the outside end replaced by `(s - f) x q + f` (+ 0),
/// q = d_f / (d_f - d_s).
fn clip_seg(pt: Q4, nrm: Q4, f: &mut VQ, s: &mut VQ) -> bool {
    let mut a = hw::sub4(s[0], pt);
    let mut b = hw::sub4(f[0], pt);
    let m = hw::mul4(a, nrm);
    a[..3].copy_from_slice(&m[..3]);
    let m = hw::mul4(b, nrm);
    b[..3].copy_from_slice(&m[..3]);
    a[3] = sum3(a);
    let az = hw::add(0, a[3]); // 1521 addw.z vf25, vf00, vf25w
    b[3] = sum3(b);
    let code = if az >> 31 != 0 { 32 } else { 0 } | if b[3] >> 31 != 0 { 16 } else { 0 };
    match code {
        0 => true,
        48 => false,
        _ => {
            let d = hw::sub(b[3], az); // 1534 subz.w vf25, vf26, vf25z
            let q = hw::div(b[3], d);
            let out: [Q4; 3] = std::array::from_fn(|k| hw::add4(hw::add4(hw::mul4(hw::sub4(s[k], f[k]), [q; 4]), f[k]), [0; 4]));
            if code == 16 {
                *f = out;
            } else {
                *s = out;
            }
            true
        }
    }
}

/// (lane lines) The line clipper (`clip::clip_line`, 1684-1730) on a segment, and vi08 as it leaves it. Each
/// plane's branch reads vi08 from BEFORE the two pairs that compute that plane's bit of 27.x: plane 1 the vi08
/// it was entered with, planes 2 and 3 the previous plane's bit, plane 4 that of plane 3 -- or 1711's 8 when
/// plane 3 was clipped -- plane 5 plane 4's. False: nothing left.
fn clip_line(o: &Obj, f: &mut VQ, s: &mut VQ, entry: u32) -> (bool, u32) {
    let v4 = o.q27[0] & 0xFFFF;
    let mut vi8 = v4 & 32;
    if entry != 0 && !clip_seg(o.clip[1], o.clip[2], f, s) {
        return (false, vi8);
    }
    let seen = vi8;
    vi8 = v4 & 2;
    if seen != 0 && !clip_seg(o.clip[0], o.clip[3], f, s) {
        return (false, vi8);
    }
    let seen = vi8;
    vi8 = v4 & 1;
    let seen4 = if seen != 0 {
        let kept = clip_seg(o.clip[0], o.clip[4], f, s);
        vi8 = 8;
        if !kept {
            return (false, 8);
        }
        8
    } else {
        let s4 = vi8;
        vi8 = 8;
        s4
    };
    vi8 = v4 & 8;
    if seen4 != 0 && !clip_seg(o.clip[0], o.clip[5], f, s) {
        return (false, vi8);
    }
    let seen = vi8;
    vi8 = v4 & 4;
    if seen != 0 && !clip_seg(o.clip[0], o.clip[6], f, s) {
        return (false, vi8);
    }
    (true, vi8)
}

/// (lane lines) A line batch's launch (`[72, 4, (12, 20, 88, 28, 44 ..), 78]`, `clip::tag4` / `lines`): per
/// segment of the strip (vertices i, i + 1) the line clipper ([`clip_line`], vi08 carried from segment to
/// segment), and for what is left the kick of 423 (1088), then the per-segment commands on the pair -- 12 the
/// projection, 20 the fog, 88 qw 327's colour, 28 the lighting -- and 44's kicks: 423, then the pair behind
/// the tag at 112 (tag 4's: NLOOP 2 with EOP, the rest of the batch's +0). Returns the kicks and vi08 after.
fn launch_lines(b: &Batch, list: &[Q4], o: &Obj, mem: &[u32]) -> Result<(Vec<(u32, KickKind, Vec<Q4>)>, u32), Refusal> {
    let cl = commands(list);
    if cl.first().map(|c| c.0) != Some(72) || cl.get(1).map(|c| c.0) != Some(4) {
        return Err(Refusal::Lines);
    }
    let end = cl.iter().position(|c| c.0 == 78).ok_or(Refusal::Lines)?;
    let seg_cmds: Vec<(u32, Q4)> = cl[2..end].iter().map(|c| (c.0, c.1)).collect();
    if seg_cmds.first().map(|c| c.0) != Some(12) || !seg_cmds.iter().all(|c| matches!(c.0, 12 | 20 | 88 | 28 | 44)) {
        return Err(Refusal::Lines);
    }
    let n = b.verts.len();
    if n < 2 {
        return Err(Refusal::Lines);
    }
    let _rtz = hw::Rtz::new();
    let vs = vqs(b);
    let (acc, scale) = kick_consts(o);
    let header = [32770, b.gif0[1], b.gif0[2], b.gif0[3]];
    let mut kicks = vec![];
    let mut vi8 = o.vi8;
    for i in 0..n - 1 {
        // VU1 holds a vertex as (pos, colour, uv): the clipper interpolates each quadword alike
        let (mut f, mut s) = (vs[i], vs[i + 1]);
        let (kept, v) = clip_line(o, &mut f, &mut s, vi8);
        vi8 = v;
        if !kept {
            continue;
        }
        kicks.push((423, KickKind::State, mem_kick(mem, 423)));
        let pair = [f, s];
        let mut outs: Vec<Out> = vec![];
        for &(t, arg) in &seg_cmds {
            match t {
                12 => outs = pair.iter().map(|v| project(o, v)).collect(),
                20 => {
                    for (k, q) in outs.iter_mut().enumerate() {
                        fog(o, &pair[k], q);
                    }
                }
                88 => outs.iter_mut().for_each(|q| q[1] = o.add),
                28 => {
                    for (k, q) in outs.iter_mut().enumerate() {
                        lit(o, &pair[k], q);
                    }
                }
                44 => {
                    let _ = arg;
                    let mut pk = vec![header];
                    for q in &outs {
                        pk.push(hw::add4(q[0], [0; 4]));
                        pk.push(hw::ftoi4(hw::madd4(acc, q[1], scale), 0));
                        pk.push(hw::ftoi4(q[2], 4));
                    }
                    kicks.push((423, KickKind::State, mem_kick(mem, 423)));
                    kicks.push((112, KickKind::Draw, pk));
                }
                _ => unreachable!(),
            }
        }
    }
    Ok((kicks, vi8))
}

/// The camera (vf01-04) times (pos, 1): `mulax`, `madday`, `maddz`, `maddw` by vf00.w (`maps::camera`).
fn camera(o: &Obj, p: Q4) -> Q4 {
    let m = &o.m;
    let a = hw::mul4(m[0], bc(p, 0));
    let a = hw::madd4(a, m[1], bc(p, 1));
    let a = hw::madd4(a, m[2], bc(p, 2));
    hw::madd4(a, m[3], [ONE; 4])
}

/// ERLENG's P: 1 / sqrt(x^2 + y^2 + z^2), summed y + x first (`rest::erleng`).
fn erleng(v: Q4) -> u32 {
    let (s0, s1, s2) = (hw::mul(v[0], v[0]), hw::mul(v[1], v[1]), hw::mul(v[2], v[2]));
    hw::div(ONE, hw::sqrt(hw::add(hw::add(s1, s0), s2)))
}

/// The specular map on one vertex (`maps::specular`, 1259-1318): `d` the pass's eleven quadwords (the select;
/// +6..+8 the frame, their w the camera's position; +9 the band's colour, its w the alpha scale; +10.xyw: the
/// UV scale, the facing bias, its scale). The reflected eye vector through the frame to (S, T) -- through
/// ERLENG and Q -- and the band's colour with the alpha scaled by the vertex's alpha / 128 and the facing.
fn specular(o: &Obj, v: &VQ, d: &[Q4], q: &mut Out) {
    let (f17, f18, f19, band, b23) = (d[6], d[7], d[8], d[9], d[10]);
    let (p, u) = (v[0], v[1]);
    let c20 = [hw::add(0, f17[3]), hw::add(0, f18[3]), hw::add(0, f19[3])];
    let v30x = hw::add(0, band[3]); // 1257
    let v28: [u32; 3] = std::array::from_fn(|i| hw::sub(p[i], c20[i])); // 1259
    let n = [hw::add(0, p[3]), u[2], u[3]]; // 1259 mr32.yz, 1261 addw.x
    let mut w27 = hw::add(ONE, v30x); // 1260 addx.w: vf00.w (1) + vf30.x (the upper's: lands last)
    let mut pp = erleng([v28[0], v28[1], v28[2], 0]); // 1261
    let cam = camera(o, p); // 1262-1265
    let v21: [u32; 3] = std::array::from_fn(|i| hw::mul(v28[i], n[i])); // 1266
    let v21w = sum3([v21[0], v21[1], v21[2], 0]); // 1267-1269
    let qq = hw::div(ONE, cam[3]); // 1269
    let v20w = hw::mul(v[2][3], 0x3C00_0000); // 1270
    let v21w = hw::mul(v21w, 0xC000_0000); // 1273
    let v31y = hw::add(0, 0x3F00_0000); // 1276
    let v22: [u32; 3] = std::array::from_fn(|i| hw::mul(n[i], v21w)); // 1277
    let v26: Q4 = [hw::add(v22[0], v28[0]), hw::add(v22[1], v28[1]), hw::add(v22[2], v28[2]), 0]; // 1281
    let mut v23z = hw::add(0, ONE); // 1283
    let a = hw::mul4(f17, bc(v26, 0)); // 1285-1287
    let a = hw::madd4(a, f18, bc(v26, 1));
    let mut r = hw::madd4(a, f19, bc(v26, 2));
    if r[2] >> 31 != 0 {
        // 1291's FMAND (z's sign) and 1294-1301
        v23z = hw::add(r[2], b23[1]);
        r[2] = vu::float::max(r[2], 0);
        pp = erleng(r);
        v23z = hw::mul(v23z, b23[3]);
    }
    let mut st = [hw::mul(r[0], pp), hw::mul(r[1], pp)]; // 1302
    v23z = vu::float::max(v23z, 0); // 1303
    w27 = hw::mul(w27, v20w); // 1304
    st = [hw::mul(st[0], b23[0]), hw::mul(st[1], b23[0])]; // 1306
    w27 = hw::mul(w27, v23z); // 1308
    st = [hw::add(st[0], v31y), hw::add(st[1], v31y)]; // 1310
    st = [hw::mul(st[0], qq), hw::mul(st[1], qq)]; // 1314
    q[1] = [band[0], band[1], band[2], w27]; // 1316
    q[0][0] = st[0]; // 1318
    q[0][1] = st[1];
}

/// A shadow map on one vertex (`maps::shadow`, 1419-1469): `d` the pass's fourteen quadwords (the select; +6..+9
/// the projection; +10 the map's position; +11 its direction, negated; +12 the range (z) and falloff (w); +13
/// the colour). The projection to (S, T) through the camera's Q, and the colour's alpha times three clamped
/// terms: the facing to the map, the facing to its direction, the range's falloff.
fn shadow(o: &Obj, v: &VQ, d: &[Q4], q: &mut Out) {
    let (f17, f18, f19, f20, f21, f27, f28) = (d[6], d[7], d[8], d[9], d[10], d[12], d[13]);
    let f23 = hw::mul4(d[11], [0xBF80_0000; 4]); // 1413
    let (p, u) = (v[0], v[1]);
    let n = [p[3], u[2], u[3]]; // 1419/1423 mr32, 1424 move, 1428 mr32: copies
    let v30: [u32; 3] = std::array::from_fn(|i| hw::sub(f21[i], p[i])); // 1419
    let a = hw::mul4(f17, bc(p, 0)); // 1420-1423
    let a = hw::madd4(a, f18, bc(p, 1));
    let a = hw::madd4(a, f19, bc(p, 2));
    let v22 = hw::madd4(a, f20, [ONE; 4]);
    let cam = camera(o, p); // 1424-1427
    let qq = hw::div(ONE, cam[3]); // 1431
    let v30: [u32; 3] = std::array::from_fn(|i| hw::mul(v30[i], n[i])); // 1432
    let w30 = sum3([v30[0], v30[1], v30[2], 0]); // 1436-1438
    let v29: [u32; 3] = std::array::from_fn(|i| hw::mul(f23[i], n[i])); // 1439
    let st = [hw::mul(v22[0], qq), hw::mul(v22[1], qq)]; // 1441
    let z31 = hw::sub(f27[2], w30); // 1442
    let w29 = sum3([v29[0], v29[1], v29[2], 0]); // 1443-1445
    let w31 = hw::mul(f27[3], z31); // 1446
    let (mx, mn) = (vu::float::max, vu::float::min);
    let w30 = mx(mn(w30, ONE), 0); // 1447, 1451
    let w29 = mx(mn(w29, ONE), 0); // 1449, 1453
    let w31 = mx(mn(w31, ONE), 0); // 1450, 1454
    let w29 = hw::mul(hw::mul(w29, w30), w31); // 1457, 1461
    q[1] = [f28[0], f28[1], f28[2], hw::mul(f28[3], w29)]; // 1465, 1469
    q[0][0] = st[0]; // 1445
    q[0][1] = st[1];
}

/// A map pass's data length after its command (quadwords): the detail layers 8 a layer, the specular map 11 a
/// pass, a shadow map 14; `None` for a command that carries none it is known to.
fn data_len(t: u32, c: Q4) -> usize {
    match t {
        48 | 50 => 8 * (c[2] & 0xFFFF) as usize,
        52 | 54 => 11 * (c[2] & 0xFFFF) as usize,
        60 | 62 => 14,
        _ => 0,
    }
}

/// A command list's quadwords from qw 340 as VU1's dispatch walks them, the commands' inline data included (a
/// detail pass, 48/50, carries eight quadwords a layer -- `.z` layers -- after it: `vi14` stepped past them), to
/// its end command (66, kept out). A command whose data length is not known here ends the walk: the consumers
/// refuse it by name.
pub fn read_list(mem: &[u32]) -> Vec<Q4> {
    let q = |a: usize| [mem[a * 4], mem[a * 4 + 1], mem[a * 4 + 2], mem[a * 4 + 3]];
    let mut out = vec![];
    let mut a = 340usize;
    while a < 400 {
        let c = q(a);
        let t = c[0] & 0xFFFF;
        if t == 66 {
            break;
        }
        let n = 1 + match t {
            48 | 50 | 52 | 54 | 60 | 62 => data_len(t, c),
            104 | 112 | 82 | 102 | 6 | 100 | 8 | 10 | 2 | 76 | 16 | 18 | 84 | 86 | 24 | 26 | 32 | 34 | 40 | 42 | 64 | 114 | 116 | 12 | 20 | 72
            | 4 | 44 | 78 | 88 | 28 => 0,
            _ => {
                out.push(c);
                break;
            }
        };
        for k in 0..n {
            out.push(q(a + k));
        }
        a += n;
    }
    out
}

/// A list's commands (tag, its quadword, the index of its first data quadword), its data stepped over.
pub fn commands(list: &[Q4]) -> Vec<(u32, Q4, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < list.len() {
        let c = list[i];
        let t = c[0] & 0xFFFF;
        out.push((t, c, i + 1));
        i += 1 + data_len(t, c);
    }
    out
}

/// A detail pass's layers (`maps::detail`, 1112-1141): per layer its select (the GIF packet at the layer's first
/// data quadword, `340 + vi14`) and its UV scale (the layer's +7.x).
fn layers(list: &[Q4], tag: u32, arg: Q4, data: usize) -> Vec<(usize, u32)> {
    let _ = tag;
    (0..(arg[2] & 0xFFFF) as usize).map(|l| (340 + data + 8 * l, list.get(data + 8 * l + 7).map_or(0, |q| q[0]))).collect()
}

/// A specular or shadow pass's passes: each its select's address (`340 + vi14`) and its data (the select first).
/// The specular map loops over `.z` passes of eleven quadwords; a shadow map is one pass of fourteen (its count
/// decremented, never looped on).
fn map_passes<'l>(list: &'l [Q4], tag: u32, arg: Q4, data: usize) -> Vec<(u32, &'l [Q4])> {
    let (n, len) = match tag {
        52 | 54 => ((arg[2] & 0xFFFF) as usize, 11),
        _ => (1, 14),
    };
    (0..n).filter_map(|k| list.get(data + len * k..data + len * (k + 1)).map(|d| ((340 + data + len * k) as u32, d))).collect()
}

/// A map pass on one vertex (52/54: [`specular`], 60/62: [`shadow`]).
fn map_vertex(tag: u32, o: &Obj, v: &VQ, d: &[Q4], q: &mut Out) {
    match tag {
        52 | 54 => specular(o, v, d, q),
        _ => shadow(o, v, d, q),
    }
}

/// What a kick sends: GS state (a select's re-kick at 330, the empty tag at 423) or triangles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KickKind {
    State,
    Draw,
}

/// The batch's vertices as VU1 holds them after the unpack.
pub fn vqs(b: &Batch) -> Vec<VQ> {
    b.verts
        .iter()
        .map(|v| {
            [
                [v.pos[0].to_bits(), v.pos[1].to_bits(), v.pos[2].to_bits(), v.normal[0].to_bits()],
                [v.uv[0].to_bits(), v.uv[1].to_bits(), v.normal[1].to_bits(), v.normal[2].to_bits()],
                v.color.map(f32::to_bits),
            ]
        })
        .collect()
}

/// The per-vertex commands of a list, applied in order to projected vertex `q` (the projection is the caller's).
fn per_vertex(o: &Obj, cmds: &[(u32, Q4)], v: &VQ, q: &mut Out) -> Result<(), Refusal> {
    for &(t, arg) in cmds {
        match t {
            16 | 18 => fog(o, v, q),
            84 | 86 => q[1] = o.add,
            32 | 34 => local(o, v, (arg[2] & 0xFFFF) as usize, q)?,
            24 | 26 => lit(o, v, q),
            _ => {}
        }
    }
    Ok(())
}

/// The ACC and scale tags 40 and 42 kick colours with: (38.w, 38.w, 38.w, 0) and (38.xyz, 327.w).
fn kick_consts(o: &Obj) -> (Q4, Q4) {
    let half = hw::add(0, o.lens[3]);
    ([half, half, half, hw::sub(ONE, ONE)], [o.lens[0], o.lens[1], o.lens[2], o.add[3]])
}

/// The triangle records' flags as tag 6 rewrites them (the back-face test).
pub fn back_flags(b: &Batch, o: &Obj) -> Vec<u32> {
    let vs = vqs(b);
    b.tris.iter().map(|t| backface(o, vs[t.v[0] as usize][0], t.normal.map(f32::to_bits), t.flags)).collect()
}

/// Tag 64's colour scale and ACC (`pipe::tag64`: it skips tag 40's `lq vf20, 38`): vf20 as tag 8 left it -- the
/// position quadword its software pipeline loaded past the last vertex, vertex n + 2's (`project`: two loads
/// before the loop, one a pass) -- with w the bias; a triangle record there with the flags word tag 6 rewrote.
pub fn lens64(b: &Batch, mem: &[u32], flags: &[u32], back: bool) -> Q4 {
    let top = b.top as usize;
    let at = (top + 4 + 3 * (b.verts.len() + 2)) % 1024;
    let mut v = mem_kick_q(mem, at);
    let rec = (top + (mem[(top + 2) * 4] & 0xFFFF) as usize) % 1024;
    let k = (at + 1024 - rec) % 1024;
    if back && k % 2 == 0 && k / 2 < flags.len() {
        v[3] = flags[k / 2];
    }
    v
}

/// Quadword `at` of VU1 memory.
fn mem_kick_q(mem: &[u32], at: usize) -> Q4 {
    [mem[at * 4], mem[at * 4 + 1], mem[at * 4 + 2], mem[at * 4 + 3]]
}

/// A kick's packet from VU1 memory at `at` (its GIF tags' length).
fn mem_kick(mem: &[u32], at: u32) -> Vec<Q4> {
    let n = vu::kick_length(mem, at);
    (0..n)
        .map(|i| {
            let a = ((at + i) % 1024) as usize * 4;
            [mem[a], mem[a + 1], mem[a + 2], mem[a + 3]]
        })
        .collect()
}

/// The batch's launch as VU1 runs it, every kick in order with what it sends: for a list without the clip path
/// (104/112, [6], [100], 8, [16], [84, [32], 24], 40) tag 100's re-kick of the select and tag 40's triangles; for
/// the clip path (104/112, [6], 2, then per drawn polygon 10, [100], [18], [86, [34], 26], 42, 76) each
/// front-facing record (bit 0) clipped by [`clip`], and per polygon left tag 10's kick of 423, tag 100's of 330
/// and tag 42's of 423 and the fan behind the GIF tag at 112 (NLOOP the polygon's count with EOP, .yz the
/// batch's +0, .w the record's bit 1; kicked when that or 39.w is non-zero). `mem` is VU1's memory at the launch
/// (the select and the tag at 423). The flag: the list went on into the map passes after the main pass (R3's).
pub fn launch(b: &Batch, list: &[[u32; 4]], o: &Obj, mem: &[u32]) -> Result<(Vec<(u32, KickKind, Vec<Q4>)>, bool), Refusal> {
    launch_all(b, list, o, mem).map(|(k, p, _, _)| (k, p))
}

/// [`launch`], and qw 39.w as the launch leaves it (tag 114 writes 0, tag 116 2: the switch the kicks read, which
/// VU1 memory keeps for later launches).
pub fn launch_all(b: &Batch, list: &[[u32; 4]], o: &Obj, mem: &[u32]) -> Result<(Vec<(u32, KickKind, Vec<Q4>)>, bool, u32, u32), Refusal> {
    let all = std::cell::Cell::new(o.all);
    if b.kind != Kind::Tris {
        let (k, v8) = launch_lines(b, list, o, mem)?;
        return Ok((k, false, o.all, v8));
    }
    match list.first().map(|c| c[0] & 0xFFFF) {
        // (82: the skinned mesh's, its vertices and face normals made by `mesh::skin_batch`)
        Some(104 | 112 | 82) => {}
        Some(t) => return Err(Refusal::Tag(t)),
        None => return Ok((vec![], false, o.all, o.vi8)),
    }
    // (lane lines) vi08 as the launch leaves it: tag 6 writes 1 (pair 737, every record); the clip path the
    // clipper's last buffer for the last record it clipped (`clip_at`)
    let vi8 = std::cell::Cell::new(o.vi8);
    let _rtz = hw::Rtz::new();
    let vs = vqs(b);
    let mut flags: Vec<u32> = b.tris.iter().map(|t| t.flags).collect();
    let cl = commands(list);
    let cmds: Vec<(u32, Q4)> = cl[1..].iter().map(|c| (c.0, c.1)).collect();
    let datas: Vec<usize> = cl[1..].iter().map(|c| c.2).collect();
    let mut kicks: Vec<(u32, KickKind, Vec<Q4>)> = vec![];
    let (acc, scale) = kick_consts(o);
    let scale_c = scale;
    let back = |flags: &mut Vec<u32>| {
        for (k, t) in b.tris.iter().enumerate() {
            flags[k] = backface(o, vs[t.v[0] as usize][0], t.normal.map(f32::to_bits), flags[k]);
        }
    };
    if let Some(ci) = cmds.iter().position(|c| c.0 == 2) {
        // the clip path
        for &(t, _) in &cmds[..ci] {
            match t {
                6 => {
                    back(&mut flags);
                    vi8.set(1);
                }
                102 => {}
                _ => return Err(Refusal::Tag(t)),
            }
        }
        let end = cmds[ci + 1..].iter().position(|c| c.0 == 76).ok_or(Refusal::Tag(2))? + ci + 1;
        let poly_cmds = &cmds[ci + 1..end];
        for &(t, _) in poly_cmds {
            if !matches!(t, 10 | 100 | 18 | 86 | 34 | 26 | 42 | 50 | 54 | 62 | 114 | 116) {
                return Err(Refusal::Tag(t));
            }
        }
        let poly_datas = &datas[ci + 1..end];
        for (k, tri) in b.tris.iter().enumerate() {
            let f = flags[k];
            if f & 1 == 0 {
                continue;
            }
            let (poly, v8) = clip_at(o, tri.v.map(|i| vs[i as usize]));
            vi8.set(v8);
            if poly.is_empty() {
                continue;
            }
            let mut outs: Vec<Out> = vec![];
            for (pi, &(t, arg)) in poly_cmds.iter().enumerate() {
                match t {
                    114 => all.set(all.get() & !0xFFFF),
                    116 => all.set((all.get() & !0xFFFF) | 2),
                    54 | 62 => {
                        // the specular / shadow map on the polygon (`maps::pass54`, `pass62`): per pass its select
                        // kicked and the polygon's ST.xy and colour rewritten; then the strip re-kicked (847)
                        for (sel, d) in map_passes(list, t, arg, poly_datas[pi]) {
                            kicks.push((sel, KickKind::State, mem_kick(mem, sel)));
                            for (i, q) in outs.iter_mut().enumerate() {
                                map_vertex(t, o, &poly[i], d, q);
                            }
                        }
                        if f & 2 == 0 && all.get() & 0xFFFF == 0 {
                            continue;
                        }
                        let mut pk = vec![[(poly.len() as u32 + 32767 + 1) & 0xFFFF, b.gif0[1], b.gif0[2], f & 2]];
                        for q in &outs {
                            pk.push(hw::add4(q[0], [0; 4]));
                            pk.push(hw::ftoi4(hw::madd4(acc, q[1], scale_c), 0));
                            pk.push(hw::ftoi4(q[2], 4));
                        }
                        kicks.push((423, KickKind::State, mem_kick(mem, 423)));
                        kicks.push((112, KickKind::Draw, pk));
                    }
                    50 => {
                        // the detail layers on the polygon (`maps::pass50`): per layer its select kicked, the
                        // polygon's ST.xy scaled in place, the strip re-kicked (tag 42's body: 847)
                        for (sel, scale) in layers(list, 50, arg, poly_datas[pi]) {
                            kicks.push((sel as u32, KickKind::State, mem_kick(mem, sel as u32)));
                            for q in outs.iter_mut() {
                                let r = hw::mul4(q[0], [scale; 4]);
                                q[0][0] = r[0];
                                q[0][1] = r[1];
                            }
                            if f & 2 == 0 && all.get() & 0xFFFF == 0 {
                                continue;
                            }
                            let mut pk = vec![[(poly.len() as u32 + 32767 + 1) & 0xFFFF, b.gif0[1], b.gif0[2], f & 2]];
                            for q in &outs {
                                pk.push(hw::add4(q[0], [0; 4]));
                                pk.push(hw::ftoi4(hw::madd4(acc, q[1], scale_c), 0));
                                pk.push(hw::ftoi4(q[2], 4));
                            }
                            kicks.push((423, KickKind::State, mem_kick(mem, 423)));
                            kicks.push((112, KickKind::Draw, pk));
                        }
                    }
                    10 => {
                        kicks.push((423, KickKind::State, mem_kick(mem, 423)));
                        outs = poly.iter().map(|v| project(o, v)).collect();
                    }
                    100 => kicks.push((330, KickKind::State, mem_kick(mem, 330))),
                    42 => {
                        if f & 2 == 0 && all.get() & 0xFFFF == 0 {
                            continue;
                        }
                        let mut pk = vec![[(poly.len() as u32 + 32767 + 1) & 0xFFFF, b.gif0[1], b.gif0[2], f & 2]];
                        for q in &outs {
                            pk.push(hw::add4(q[0], [0; 4]));
                            pk.push(hw::ftoi4(hw::madd4(acc, q[1], scale), 0));
                            pk.push(hw::ftoi4(q[2], 4));
                        }
                        kicks.push((423, KickKind::State, mem_kick(mem, 423)));
                        kicks.push((112, KickKind::Draw, pk));
                    }
                    _ => {
                        let pc = [(t, cmds.iter().find(|c| c.0 == t).map_or([0; 4], |c| c.1))];
                        for (i, q) in outs.iter_mut().enumerate() {
                            per_vertex(o, &pc, &poly[i], q)?;
                        }
                    }
                }
            }
        }
        return Ok((kicks, false, all.get(), vi8.get()));
    }
    // without the clip path
    let mut out: Vec<Out> = vec![];
    // tag 40's kick (and its body's, the detail layers' re-kick): each drawn record's three vertices
    // (tag 64's: the GIF tag from qw 26 -- the shadow map's render)
    let gif64 = std::cell::Cell::new(None::<(Q4, Q4)>);
    let tri_kicks = |out: &Vec<Out>, flags: &Vec<u32>, kicks: &mut Vec<(u32, KickKind, Vec<Q4>)>| -> Result<(), Refusal> {
        let (mut gif, acc, scale) = match gif64.get() {
            Some((a, s)) => (mem_kick_q(mem, 26), a, s),
            None => (b.gif, acc, scale),
        };
        gif[0] = 32771;
        for (k, tri) in b.tris.iter().enumerate() {
            let f = flags[k];
            if f & 1 == 0 || (f & 2 == 0 && all.get() & 0xFFFF == 0) {
                continue;
            }
            let mut kq = vec![gif];
            for &v in &tri.v {
                let p = out.get(v as usize).ok_or(Refusal::Tag(8))?;
                kq.push(p[0]);
                kq.push(hw::ftoi4(hw::madd4(acc, p[1], scale), 0));
                kq.push(hw::ftoi4(p[2], 4));
            }
            kicks.push((290, KickKind::Draw, kq));
        }
        Ok(())
    };
    for (i, &(t, arg)) in cmds.iter().enumerate() {
        match t {
            6 => {
                back(&mut flags);
                vi8.set(1);
            }
            // tag 102: the skinned mesh's face normals (in the batch: `mesh::skin_batch`)
            102 => {}
            100 => kicks.push((330, KickKind::State, mem_kick(mem, 330))),
            8 => out = vs.iter().map(|v| project(o, v)).collect(),
            16 | 84 | 32 | 24 => {
                for (k, q) in out.iter_mut().enumerate() {
                    per_vertex(o, &[(t, arg)], &vs[k], q)?;
                }
            }
            40 => tri_kicks(&out, &flags, &mut kicks)?,
            64 => {
                // tag 64 (813): tag 40's kick behind qw 26's GIF tag, vf20 as tag 8 left it ([`lens64`])
                let back = cmds[..i].iter().any(|c| c.0 == 6);
                let o64 = Obj { lens: lens64(b, mem, &flags, back), ..o.clone() };
                gif64.set(Some(kick_consts(&o64)));
                tri_kicks(&out, &flags, &mut kicks)?;
                gif64.set(None);
            }
            114 => all.set(all.get() & !0xFFFF),
            116 => all.set((all.get() & !0xFFFF) | 2),
            48 => {
                // the detail layers (`maps::pass48`): per layer its select kicked, every projected vertex's ST.xy
                // scaled in place, the triangles re-kicked (tag 40's body: 752)
                for (sel, sc) in layers(list, 48, arg, datas[i]) {
                    kicks.push((sel as u32, KickKind::State, mem_kick(mem, sel as u32)));
                    for q in out.iter_mut() {
                        let r = hw::mul4(q[0], [sc; 4]);
                        q[0][0] = r[0];
                        q[0][1] = r[1];
                    }
                    tri_kicks(&out, &flags, &mut kicks)?;
                }
            }
            52 | 60 => {
                // the specular / shadow map (`maps::pass52`, `pass60`): per pass its select kicked and every
                // vertex's ST.xy and colour rewritten from the batch's own vertices; then the triangles re-kicked
                for (sel, d) in map_passes(list, t, arg, datas[i]) {
                    kicks.push((sel, KickKind::State, mem_kick(mem, sel)));
                    for (k, q) in out.iter_mut().enumerate() {
                        map_vertex(t, o, &vs[k], d, q);
                    }
                }
                tri_kicks(&out, &flags, &mut kicks)?;
            }
            // the other map passes (light maps, the projected map): after the main pass's triangles
            56 | 58 | 118 | 120 if i > 0 && !out.is_empty() => return Ok((kicks, true, all.get(), vi8.get())),
            t => return Err(Refusal::Tag(t)),
        }
    }
    Ok((kicks, false, all.get(), vi8.get()))
}

/// The batch's triangle kicks (tag 40's: every other kick left out) -- [`launch`] for a list without the clip
/// path, as the first check compared them.
pub fn kicks(b: &Batch, list: &[[u32; 4]], o: &Obj) -> Result<(Vec<Kick>, bool), Refusal> {
    if list.iter().any(|c| c[0] & 0xFFFF == 2) {
        return Err(Refusal::Tag(2));
    }
    let mem = vec![0u32; 4096];
    let (k, part) = launch(b, list, o, &mem)?;
    Ok((
        k.into_iter()
            .filter(|(_, kind, _)| *kind == KickKind::Draw)
            .map(|(_, _, d)| std::array::from_fn(|i| d[i]))
            .collect(),
        part,
    ))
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
        pending: Option<(Result<(Vec<Vec<[u32; 4]>>, bool), Refusal>, Vec<[u32; 4]>)>,
        batches: u64,
        equal: u64,
        partial: u64,
        clipped: u64,
        lists: std::collections::BTreeMap<String, u64>,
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
        let mesh = super::super::mesh::batch_at;
        let b = match pc {
            873 => mesh(&vu.mem, vu.state.top),
            // the skinned mesh's last launch (its bones ran on VU1)
            1656 => super::super::mesh::skin_batch(&vu.mem, &vu.state.vi, vu.state.top),
            _ => return,
        };
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let list = read_list(&vu.mem);
        let Ok(b) = b else { return };
        let r = launch(&b, &list, &Obj::from_vu1(vu), &vu.mem).map(|(k, p)| (k.into_iter().map(|x| x.2).collect(), p));
        s.pending = Some((r, list));
    }

    /// After the launch: its kicks (address, quadwords), every one, against [`launch`]'s in order.
    pub fn after(k: &[(u32, Vec<[u32; 4]>)]) {
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let Some((p, list)) = s.pending.take() else { return };
        s.batches += 1;
        match p {
            Err(r) => {
                if std::env::var_os("NATIVE_VERTEX_LISTS").is_some() {
                    let tags: Vec<u32> = commands(&list).iter().map(|c| c.0).collect();
                    *s.lists.entry(format!("{r:?} {tags:?}")).or_default() += 1;
                }
                *s.refused.entry(r).or_default() += 1
            }
            Ok((ours, part)) => {
                let mut theirs: Vec<&Vec<[u32; 4]>> = k.iter().map(|(_, d)| d).collect();
                if part {
                    // the main pass: VU1's first kicks (the passes' come after)
                    theirs.truncate(ours.len());
                }
                let same = ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(a, b)| a.as_slice() == b.as_slice());
                if same {
                    s.equal += 1;
                    s.partial += part as u64;
                    s.tris += ours.len() as u64;
                    if list.iter().any(|c| c[0] & 0xFFFF == 2) {
                        s.clipped += 1;
                    }
                } else {
                    s.differ += 1;
                    if s.first.is_none() {
                        let i = (0..ours.len().max(theirs.len())).find(|&i| ours.get(i).map(|v| v.as_slice()) != theirs.get(i).map(|v| v.as_slice()));
                        s.first = Some(format!(
                            "batch {} (list {:?}): {} kicks here, {} VU1's; first differing {:?}: here {:08x?}, VU1 {:08x?}",
                            s.batches,
                            list.iter().map(|c| c[0] & 0xFFFF).collect::<Vec<_>>(),
                            ours.len(),
                            theirs.len(),
                            i,
                            i.and_then(|i| ours.get(i)),
                            i.and_then(|i| theirs.get(i))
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
            "[native] vertex check: {} batches; {} computed and equal ({} through the clip path, {} the main pass before map passes; {} kicks), {} differ; refused {:?}",
            s.batches, s.equal, s.clipped, s.partial, s.tris, s.differ, s.refused
        );
        if let Some(f) = &s.first {
            eprintln!("[native]   first difference: {f}");
        }
        let mut l: Vec<_> = s.lists.iter().collect();
        l.sort_by_key(|x| std::cmp::Reverse(*x.1));
        for (k, n) in l.iter().take(12) {
            eprintln!("[native]   refused {n:>6}  {k}");
        }
    }
}

// ---- (lane r1, R1d step 3) the GPU's draw ------------------------------------------------------------

static GPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the batches the native renderer takes are drawn by its vertex shader (render's `vs_native`), not
/// VU1: off unless a GS with a native hook set it ([`set_gpu`]; the viewer does with its GPU back end, unless
/// `--exact-gs`). A GS without the hook would drop the draws.
pub fn gpu_on() -> bool {
    GPU.load(std::sync::atomic::Ordering::Relaxed)
}

/// The native renderer on or off ([`gpu_on`]).
pub fn set_gpu(on: bool) {
    GPU.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The words each triangle vertex carries to `vs_native` (render's layout): the vertex's position quadword (w
/// the normal's x) and UV quadword (zw the normal's y, z) as the unpack converted them, its colour, the face's
/// normal, the face's first vertex's position quadword, the record's flag word.
pub const VERT_WORDS: usize = 21;

/// The per-draw quadwords `vs_native` reads (`obj`): 0-3 vf01-04, 4 the eye (30), 5 the lens (38), 6 qw 327, 7/8
/// the fog (28/29), 9-11 vf05-07, 12-15 vf09-12, 16 qw 27, 17 (tags, lights, 39.w, a detail layer's UV scale), 18.. the lights.
pub const OBJ_QWS: usize = 18 + 2 * MAX_LIGHTS;
pub const MAX_LIGHTS: usize = 16;
/// `obj[17].x`'s bits: which commands the list runs.
pub const T_FOG: u32 = 2;
pub const T_FILL: u32 = 4;
pub const T_LIT: u32 = 8;
pub const T_LOCAL: u32 = 16;

/// A batch's GPU draw: the commands its list runs, as `obj[17]` names them, and the per-draw words. `Err`: a
/// list the vertex shader does not take (the map passes, tints, line batches...): VU1 runs it.
pub fn gpu_obj(b: &Batch, list: &[[u32; 4]], o: &Obj) -> Result<Vec<[u32; 4]>, Refusal> {
    if b.kind != Kind::Tris {
        return Err(Refusal::Lines);
    }
    // the clip path: the CPU clips (gpu_clip) and has applied the back-face test; the per-polygon commands are
    // the vertex shader's
    let cmds = commands(list);
    let (mut tags, mut nl, mut drawn) = (0u32, 0usize, false);
    for (i, &(t, c, _)) in cmds.iter().enumerate() {
        match t {
            104 | 112 | 82 if i == 0 => {}
            102 => {}
            // the back-face test: applied to the flags on the CPU ([`gpu_words`])
            6 => {}
            100 | 8 | 10 | 2 | 76 => {}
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
            40 | 42 | 64 => drawn = true,
            // the detail layers: drawn again by the caller with their scale (`with_pass`)
            48 | 50 if drawn => {}
            // the specular and shadow maps: drawn again by the caller with their data (`with_pass`)
            52 | 54 | 60 | 62 if drawn => {}
            // the passes' open and close: 39.w (gpu_clip's per-polygon test; the draws' own `all`)
            114 | 116 => {}
            t => return Err(Refusal::Tag(t)),
        }
    }
    if !drawn {
        return Err(Refusal::Tag(0));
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
    v[17] = [tags, nl as u32, o.all & 0xFFFF, 0];
    for k in 0..2 * nl {
        v[18 + k] = o.lights[k];
    }
    Ok(v)
}

/// Two convex polygons (screen 12.4 integers, in order) overlap in their interiors: no separating axis among
/// either's edge normals (touching allowed: the fill rule gives a shared edge's pixels to one side).
fn overlap(a: &[[i64; 2]], b: &[[i64; 2]]) -> bool {
    let sep = |p: &[[i64; 2]], q: &[[i64; 2]]| {
        (0..p.len()).any(|i| {
            let (u, v) = (p[i], p[(i + 1) % p.len()]);
            let n = [v[1] - u[1], u[0] - v[0]];
            if n == [0, 0] {
                return false;
            }
            let pr = |w: &[i64; 2]| n[0] * w[0] + n[1] * w[1];
            let (pa, pb) = (p.iter().map(pr), q.iter().map(pr));
            let (amin, amax) = (pa.clone().min().unwrap(), pa.max().unwrap());
            let (bmin, bmax) = (pb.clone().min().unwrap(), pb.max().unwrap());
            amax <= bmin || bmax <= amin
        })
    };
    !(sep(a, b) || sep(b, a))
}

/// (the clip path on the GPU) The batch's front-facing, kicked records (bit 0 after tag 6's test; bit 1 or 39.w)
/// clipped on the CPU as VU1 clips them ([`clip`]), each polygon a fan from its first vertex: the triangle-vertex
/// words (flags 3: drawn, the back-face test done) and the triangles' count; and the state kicks a polygon makes
/// before its fan (tag 10's and tag 42's of 423, tag 100's of 330), once; the polygons' words per draw (the strip, then each
/// map pass's: [`pass_draws`]' order, 39.w as each polygon's commands leave it); 39.w after the last polygon;
/// and the draws grouped in VU1's order: VU1 draws per polygon -- its strip, then each pass's --
/// and a later polygon's strip over an earlier one's pass is not the same picture as all strips first (M51's
/// rock: 99.91% within 8). Polygons are kept in one group until the next overlaps one already in it (an exact
/// interior test on their screen places); within a group, all strips then each pass is VU1's picture. Each
/// group: per draw, its (index, first triangle, count).
pub fn gpu_clip(
    b: &Batch,
    list: &[[u32; 4]],
    o: &Obj,
    mem: &[u32],
) -> Result<(Vec<Vec<[u32; 4]>>, Vec<(Vec<u32>, u32)>, Vec<Vec<(usize, u32, u32)>>, u32, u32), Refusal> {
    let _rtz = hw::Rtz::new();
    let vs = vqs(b);
    let cmds = commands(list);
    let back = cmds.iter().take_while(|c| c.0 != 2).any(|c| c.0 == 6);
    let rekick = cmds.iter().skip_while(|c| c.0 != 2).any(|c| c.0 == 100);
    // the polygon loop's commands: 39.w through it (114: 0, 116: 2; a polygon's kicks read it as the polygons
    // before and its own commands so far left it) and its draws -- the strip (42: draw 0), each detail layer
    // (50), a specular map (54: one draw, its passes rewrite the same vertices), a shadow map (62) -- in
    // [`pass_draws`]' order
    enum L {
        All(u32),
        Draw(usize),
    }
    let mut lt = vec![];
    let mut nd = 1;
    // a specular or shadow map's draw computes its vertices with the map's data
    let mut maps: Vec<Option<(u32, Vec<Q4>)>> = vec![None];
    for &(t, c, d) in cmds.iter().skip_while(|c| c.0 != 2) {
        match t {
            114 => lt.push(L::All(0)),
            116 => lt.push(L::All(2)),
            42 => lt.push(L::Draw(0)),
            50 => {
                for _ in 0..(c[2] & 0xFFFF) {
                    lt.push(L::Draw(nd));
                    maps.push(None);
                    nd += 1;
                }
            }
            54 | 62 => {
                lt.push(L::Draw(nd));
                // (the specular map: its last pass's data, each pass rewriting the same vertices)
                maps.push(map_passes(list, t, c, d).last().map(|p| (t, p.1.to_vec())));
                nd += 1;
            }
            _ => {}
        }
    }
    let mut all = o.all;
    // vi08 as the launch leaves it (see `launch_all`)
    let mut vi8 = if back { 1 } else { o.vi8 };
    let mut draws: Vec<(Vec<u32>, u32)> = vec![(vec![], 0); nd];
    let mut groups: Vec<Vec<(usize, u32, u32)>> = vec![];
    // the group being built: its polygons' screen places (and bounds), each draw's range
    let mut cur: Vec<(Vec<[i64; 2]>, [i64; 4])> = vec![];
    let mut range: Vec<Option<(u32, u32)>> = vec![None; nd];
    let close = |range: &mut Vec<Option<(u32, u32)>>, groups: &mut Vec<Vec<(usize, u32, u32)>>| {
        let g: Vec<_> = range.iter().enumerate().filter_map(|(k, r)| r.map(|(f, n)| (k, f, n))).collect();
        if !g.is_empty() {
            groups.push(g);
        }
        range.iter_mut().for_each(|r| *r = None);
    };
    let mut any = false;
    for t in &b.tris {
        let mut f = t.flags;
        if back {
            f = backface(o, vs[t.v[0] as usize][0], t.normal.map(f32::to_bits), f);
        }
        if f & 1 == 0 {
            continue;
        }
        let (poly, v8) = clip_at(o, t.v.map(|i| vs[i as usize]));
        vi8 = v8;
        if poly.is_empty() {
            continue;
        }
        any = true;
        // the polygon's vertices projected once (tag 10)
        let pp: Vec<Out> = poly.iter().map(|v| project(o, v)).collect();
        if nd > 1 {
            // the polygon's screen place (FTOI4 of the projected x, y, as kicked)
            let sp: Vec<[i64; 2]> = pp
                .iter()
                .map(|q| {
                    let x = hw::ftoi4(q[2], 4);
                    [x[0] as i32 as i64, x[1] as i32 as i64]
                })
                .collect();
            let bb = sp.iter().fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            let hit = cur.iter().any(|(q, qb)| bb[0] < qb[2] && qb[0] < bb[2] && bb[1] < qb[3] && qb[1] < bb[3] && overlap(&sp, q));
            if hit {
                close(&mut range, &mut groups);
                cur.clear();
            }
            cur.push((sp, bb));
        }
        for l in &lt {
            match *l {
                L::All(v) => all = (all & !0xFFFF) | v,
                L::Draw(k) => {
                    if f & 2 == 0 && all & 0xFFFF == 0 {
                        continue;
                    }
                    let (words, tris) = &mut draws[k];
                    let n = poly.len().saturating_sub(2) as u32;
                    let r = range[k].get_or_insert((*tris, 0));
                    r.1 += n;
                    let md = maps[k].as_ref().map(|(t, d)| (*t, d.as_slice()));
                    for i in 1..poly.len().saturating_sub(1) {
                        for j in [0, i, i + 1] {
                            vert_words(words, o, &poly[j], pp[j], 3, md);
                        }
                        *tris += 1;
                    }
                }
            }
        }
    }
    let mut state = vec![];
    if any {
        state.push(mem_kick(mem, 423));
        if rekick {
            state.push(mem_kick(mem, 330));
        }
    }
    close(&mut range, &mut groups);
    Ok((state, draws, groups, all, vi8))
}

/// A map pass's draw after the batch's main one: what changes in its per-draw quadwords.
#[derive(Clone, Debug)]
pub enum PassDraw {
    /// a detail layer: the ST scales of the layers so far, in order (VU1 scales the projected ST in place)
    Scale(Vec<u32>),
    /// a specular (52/54) or shadow map (60/62): its tag and its last pass's quadwords from +6 (computed on the
    /// CPU: [`gpu_words`])
    Map(u32, Vec<Q4>),
}

/// A list's map-pass draws in order, each with the selects kicked before it and 39.w as the list has left it there
/// (114 writes 0 before the passes, 116 2 after: a pass after 114 redraws only the records with bit 1) (a specular map's every pass's,
/// only its last pass's data drawn: each pass rewrites the vertices from the batch's own). A detail layer after
/// a specular or shadow map (it would scale that map's ST) and the light and projected maps are refused.
pub fn pass_draws(list: &[[u32; 4]], all0: u32) -> Result<Vec<(Vec<u32>, PassDraw, u32)>, Refusal> {
    let mut all = all0 & 0xFFFF;
    let mut acc: Vec<u32> = vec![];
    let mut mapped = false;
    let mut out = vec![];
    for (t, c, d) in commands(list) {
        match t {
            48 | 50 => {
                if mapped {
                    return Err(Refusal::Tag(t));
                }
                for (sel, sc) in layers(list, t, c, d) {
                    acc.push(sc);
                    if acc.len() > 3 {
                        return Err(Refusal::Tag(t));
                    }
                    out.push((vec![sel as u32], PassDraw::Scale(acc.clone()), all));
                }
            }
            52 | 54 | 60 | 62 => {
                let ps = map_passes(list, t, c, d);
                let Some(last) = ps.last() else { return Err(Refusal::Tag(t)) };
                out.push((ps.iter().map(|p| p.0).collect(), PassDraw::Map(t, last.1[6..].to_vec()), all));
                mapped = true;
            }
            56 | 58 | 118 | 120 => return Err(Refusal::Tag(t)),
            114 => all = 0,
            116 => all = 2,
            _ => {}
        }
    }
    Ok(out)
}

/// The per-draw quadwords of a map pass's draw: `obj` with the 39.w it draws under (`obj[17].z`) and qw 51:
/// a detail layer's scales (.yzw, in order; 0 none) or a map's mode 3 (.x: STQ and colour from the words).
pub fn with_pass(obj: &[[u32; 4]], p: &PassDraw, all: u32) -> Vec<[u32; 4]> {
    let mut v = obj.to_vec();
    v[17][2] = all & 0xFFFF;
    v.resize(52, [0; 4]);
    match p {
        PassDraw::Scale(s) => {
            for (k, &x) in s.iter().enumerate() {
                v[51][1 + k] = x;
            }
        }
        PassDraw::Map(..) => v[51][0] = 3,
    }
    v
}

/// A batch's triangle-vertex words ([`VERT_WORDS`] a vertex, three a triangle, in record order).
/// One triangle vertex's words for the shader (`vs_native`'s `NIn`; `q` its projection, tag 8's): the position, UV and colour quadwords as
/// unpacked, then -- computed here in VU1's arithmetic -- the projected (X, Y, Z) x Q (tag 8's: later draws
/// depth-test against it; the shader's f32 projection was an ulp off and M51 `--play`'s grass, rooted in the
/// terrain, speckled: 99.27% within 8, now 100%), the projected (S, T, Q) (a detail layer scales it in place,
/// exactly: the shader's RTZ multiply) and the record's flags (tag 6's test applied). A specular or shadow
/// map's draw (`map`: its tag and data) puts the map's STQ in the UV slot and its colour in the colour slot
/// (mode 3): the reflection's and the projection's ST are large where the texture repeats, so an f32 ulp
/// picks another texel.
fn vert_words(out: &mut Vec<u32>, o: &Obj, v: &VQ, mut q: Out, flags: u32, map: Option<(u32, &[Q4])>) {
    let st = q[0];
    out.extend(v[0]);
    match map {
        Some((t, d)) => {
            map_vertex(t, o, v, d, &mut q);
            out.extend([q[0][0], q[0][1], q[0][2], 0]);
            out.extend(q[1]);
        }
        None => {
            out.extend(v[1]);
            out.extend(v[2]);
        }
    }
    out.extend([q[2][0], q[2][1], q[2][2], 0]);
    out.extend([st[0], st[1], st[2], 0]);
    out.push(flags);
}

/// 39.w as a list without the clip path leaves it: its last 114 (0) or 116 (2), else as it was.
pub fn all_after(list: &[[u32; 4]], all: u32) -> u32 {
    commands(list).iter().fold(all, |a, c| match c.0 {
        114 => a & !0xFFFF,
        116 => (a & !0xFFFF) | 2,
        _ => a,
    })
}

/// A map's data as [`specular`] and [`shadow`] read it (the pass's quadwords from +6: six placeholders before).
pub fn map_data(data: &[Q4]) -> Vec<Q4> {
    let mut d = vec![[0u32; 4]; 6];
    d.extend_from_slice(data);
    d
}

/// (lane gskick) The batch's vertex words ([`vert_words`], one a vertex, flagged drawn) for an indexed draw, and
/// each record's flags after the back-face test (tag 6) when `back`; `map` for a specular or shadow map's draw.
/// The per-triangle-vertex form uploaded ~3 times the data: 2.7 MB a frame on M51 `--play`.
pub fn gpu_vertices(b: &Batch, o: &Obj, back: bool, map: Option<(u32, &[Q4])>) -> (Vec<u32>, Vec<u32>) {
    let _rtz = hw::Rtz::new();
    let vs = vqs(b);
    let mut out = Vec::with_capacity(vs.len() * VERT_WORDS);
    for v in &vs {
        vert_words(&mut out, o, v, project(o, v), 3, map);
    }
    let flags = b
        .tris
        .iter()
        .map(|t| if back { backface(o, vs[t.v[0] as usize][0], t.normal.map(f32::to_bits), t.flags) } else { t.flags })
        .collect();
    (out, flags)
}

/// The triangles a draw under 39.w `all` kicks (tag 40's test: flag bit 0, and bit 1 or 39.w), as indices.
pub fn drawn_indices(b: &Batch, flags: &[u32], all: u32) -> Vec<u32> {
    let mut v = Vec::with_capacity(b.tris.len() * 3);
    for (t, &f) in b.tris.iter().zip(flags) {
        if f & 1 != 0 && (f & 2 != 0 || all & 0xFFFF != 0) {
            v.extend(t.v);
        }
    }
    v
}

