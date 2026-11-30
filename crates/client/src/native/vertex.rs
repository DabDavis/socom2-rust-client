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
    let x0 = [0u32; 4];
    let planes: [(Q4, Q4); 5] = [(o.clip[1], o.clip[2]), (o.clip[0], o.clip[3]), (o.clip[0], o.clip[4]), (o.clip[0], o.clip[5]), (o.clip[0], o.clip[6])];
    let mut poly: Vec<VQ> = tri.to_vec();
    for (pt, nrm) in planes {
        if poly.is_empty() {
            return poly;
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
    poly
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
            48 | 50 => 8 * (c[2] & 0xFFFF) as usize,
            104 | 112 | 6 | 100 | 8 | 10 | 2 | 76 | 16 | 18 | 84 | 86 | 24 | 26 | 32 | 34 | 40 | 42 | 64 | 114 | 116 | 12 | 20 | 72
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
        i += 1 + if matches!(t, 48 | 50) { 8 * (c[2] & 0xFFFF) as usize } else { 0 };
    }
    out
}

/// A detail pass's layers (`maps::detail`, 1112-1141): per layer its select (the GIF packet at the layer's first
/// data quadword, `340 + vi14`) and its UV scale (the layer's +7.x).
fn layers(list: &[Q4], tag: u32, arg: Q4, data: usize) -> Vec<(usize, u32)> {
    let _ = tag;
    (0..(arg[2] & 0xFFFF) as usize).map(|l| (340 + data + 8 * l, list.get(data + 8 * l + 7).map_or(0, |q| q[0]))).collect()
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
    launch_all(b, list, o, mem).map(|(k, p, _)| (k, p))
}

/// [`launch`], and qw 39.w as the launch leaves it (tag 114 writes 0, tag 116 2: the switch the kicks read, which
/// VU1 memory keeps for later launches).
pub fn launch_all(b: &Batch, list: &[[u32; 4]], o: &Obj, mem: &[u32]) -> Result<(Vec<(u32, KickKind, Vec<Q4>)>, bool, u32), Refusal> {
    let all = std::cell::Cell::new(o.all);
    if b.kind != Kind::Tris {
        return Err(Refusal::Lines);
    }
    match list.first().map(|c| c[0] & 0xFFFF) {
        Some(104 | 112) => {}
        Some(t) => return Err(Refusal::Tag(t)),
        None => return Ok((vec![], false, o.all)),
    }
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
                6 => back(&mut flags),
                _ => return Err(Refusal::Tag(t)),
            }
        }
        let end = cmds[ci + 1..].iter().position(|c| c.0 == 76).ok_or(Refusal::Tag(2))? + ci + 1;
        let poly_cmds = &cmds[ci + 1..end];
        for &(t, _) in poly_cmds {
            if !matches!(t, 10 | 100 | 18 | 86 | 34 | 26 | 42 | 50 | 114 | 116) {
                return Err(Refusal::Tag(t));
            }
        }
        let poly_datas = &datas[ci + 1..end];
        for (k, tri) in b.tris.iter().enumerate() {
            let f = flags[k];
            if f & 1 == 0 {
                continue;
            }
            let poly = clip(o, tri.v.map(|i| vs[i as usize]));
            if poly.is_empty() {
                continue;
            }
            let mut outs: Vec<Out> = vec![];
            for (pi, &(t, arg)) in poly_cmds.iter().enumerate() {
                match t {
                    114 => all.set(all.get() & !0xFFFF),
                    116 => all.set((all.get() & !0xFFFF) | 2),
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
        return Ok((kicks, false, all.get()));
    }
    // without the clip path
    let mut out: Vec<Out> = vec![];
    // tag 40's kick (and its body's, the detail layers' re-kick): each drawn record's three vertices
    let tri_kicks = |out: &Vec<Out>, flags: &Vec<u32>, kicks: &mut Vec<(u32, KickKind, Vec<Q4>)>| -> Result<(), Refusal> {
        let mut gif = b.gif;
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
            6 => back(&mut flags),
            100 => kicks.push((330, KickKind::State, mem_kick(mem, 330))),
            8 => out = vs.iter().map(|v| project(o, v)).collect(),
            16 | 84 | 32 | 24 => {
                for (k, q) in out.iter_mut().enumerate() {
                    per_vertex(o, &[(t, arg)], &vs[k], q)?;
                }
            }
            40 => tri_kicks(&out, &flags, &mut kicks)?,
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
            // the other map passes: after the main pass's triangles (R3's)
            52..=62 | 118 | 120 if i > 0 && !out.is_empty() => return Ok((kicks, true, all.get())),
            t => return Err(Refusal::Tag(t)),
        }
    }
    Ok((kicks, false, all.get()))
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
        if pc != 873 {
            return;
        }
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let list = read_list(&vu.mem);
        let Ok(b) = super::super::mesh::batch_at(&vu.mem, vu.state.top) else { return };
        let r = launch(&b, &list, &Obj::from_vu(&vu.state.vf, &vu.mem), &vu.mem).map(|(k, p)| (k.into_iter().map(|x| x.2).collect(), p));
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
                if std::env::var_os("R1_REFUSED_LISTS").is_some() {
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
/// the fog (28/29), 9-11 vf05-07, 12-15 vf09-12, 16 qw 27, 17 (tags, lights, 39.w, a detail layer's UV scale), 18.. the lights.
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

/// A batch's GPU draw: the commands its list runs, as `obj[17]` names them, and the per-draw words. `Err`: a
/// list the vertex shader does not take (the map passes, tints, line batches...): VU1 runs it.
pub fn gpu_obj(b: &Batch, list: &[[u32; 4]], o: &Obj) -> Result<Vec<[u32; 4]>, Refusal> {
    if b.kind != Kind::Tris {
        return Err(Refusal::Lines);
    }
    // the clip path: the CPU clips (gpu_clip) and has applied the back-face test; the per-polygon commands are
    // the vertex shader's
    let cmds = commands(list);
    let clip = cmds.iter().any(|c| c.0 == 2);
    let (mut tags, mut nl, mut drawn) = (0u32, 0usize, false);
    for (i, &(t, c, _)) in cmds.iter().enumerate() {
        match t {
            104 | 112 if i == 0 => {}
            6 => {
                if !clip {
                    tags |= T_BACK
                }
            }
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
            40 | 42 => drawn = true,
            // the detail layers: drawn again by the caller with their scale (`with_scale`)
            48 | 50 if drawn => {}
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

/// (the clip path on the GPU) The batch's front-facing, kicked records (bit 0 after tag 6's test; bit 1 or 39.w)
/// clipped on the CPU as VU1 clips them ([`clip`]), each polygon a fan from its first vertex: the triangle-vertex
/// words (flags 3: drawn, the back-face test done) and the triangles' count; and the state kicks a polygon makes
/// before its fan (tag 10's and tag 42's of 423, tag 100's of 330), once.
pub fn gpu_clip(b: &Batch, list: &[[u32; 4]], o: &Obj, mem: &[u32]) -> Result<(Vec<Vec<[u32; 4]>>, Vec<u32>, u32, u32), Refusal> {
    let _rtz = hw::Rtz::new();
    let vs = vqs(b);
    let cmds = commands(list);
    let back = cmds.iter().take_while(|c| c.0 != 2).any(|c| c.0 == 6);
    let rekick = cmds.iter().skip_while(|c| c.0 != 2).any(|c| c.0 == 100);
    // 39.w through the polygon loop: a polygon's kicks read it as the polygons before left it (114: 0, 116: 2)
    let loop_tags: Vec<u32> = cmds.iter().skip_while(|c| c.0 != 2).map(|c| c.0).collect();
    let mut all = o.all;
    let mut words = vec![];
    let mut tris = 0u32;
    let mut any = false;
    for t in &b.tris {
        let mut f = t.flags;
        if back {
            f = backface(o, vs[t.v[0] as usize][0], t.normal.map(f32::to_bits), f);
        }
        if f & 1 == 0 {
            continue;
        }
        let poly = clip(o, t.v.map(|i| vs[i as usize]));
        if poly.is_empty() {
            continue;
        }
        any = true;
        let drawn = f & 2 != 0 || all & 0xFFFF != 0;
        for &t in &loop_tags {
            match t {
                114 => all &= !0xFFFF,
                116 => all = (all & !0xFFFF) | 2,
                _ => {}
            }
        }
        if !drawn {
            continue;
        }
        for i in 1..poly.len().saturating_sub(1) {
            for v in [poly[0], poly[i], poly[i + 1]] {
                words.extend(v[0]);
                words.extend(v[1]);
                words.extend(v[2]);
                words.extend([0u32; 8]);
                words.push(3);
            }
            tris += 1;
        }
    }
    let mut state = vec![];
    if any {
        state.push(mem_kick(mem, 423));
        if rekick {
            state.push(mem_kick(mem, 330));
        }
    }
    Ok((state, words, tris, all))
}

/// The per-draw quadwords of a detail layer's draw: `obj` with its UV scale (`obj[17].w`, the layers' scales so
/// far multiplied: each layer scales the projected ST in place).
pub fn with_scale(obj: &[[u32; 4]], scale: u32) -> Vec<[u32; 4]> {
    let mut v = obj.to_vec();
    v[17][3] = scale;
    v
}

/// The detail layers of a list (48 or 50): each its select's address and its scale multiplied into those before
/// (in VU1's arithmetic).
pub fn detail_layers(list: &[[u32; 4]]) -> Vec<(u32, u32)> {
    let _rtz = hw::Rtz::new();
    let mut acc = ONE;
    let mut out = vec![];
    for (t, c, d) in commands(list) {
        if matches!(t, 48 | 50) {
            for (sel, sc) in layers(list, t, c, d) {
                acc = hw::mul(acc, sc);
                out.push((sel as u32, acc));
            }
        }
    }
    out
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
