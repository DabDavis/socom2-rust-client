//! (lane r1, R1a) A VU1 geometry batch decoded on the CPU: what VIF1 leaves at TOP when a visual's chain
//! launches the renderer (MSCNT, resuming at pair 873), turned into vertices and triangles as the microprogram's
//! unpack converts them (`vu::native::vu1::pipe::tag104` / `tag112`, pairs 356-446).
//!
//! The batch at TOP (quadwords; the layout the chain's UNPACKs write, read by tags 104/112 and 40):
//! - +1: the GIF tag the triangles are kicked behind (tag 40's `lq vf19, 1(vi01)`)
//! - +2: x the triangle records' offset from TOP, z the vertex count, w the triangle count
//! - +3: the position offset (xyz, tag 104) or scale (w, tag 112)
//! - +4 on: three quadwords a vertex -- position (xyz ITOF4 plus +3, or ITOF15 times +3.w; w the normal's x,
//!   ITOF15), UV (xy ITOF12; zw the normal's y, z, ITOF15), colour (ITOF0)
//! - +2.x on: two quadwords a triangle -- x/y/z the vertices' offsets into the projected buffer at qw 40 (three
//!   quadwords a vertex, so a multiple of 3 below 3 x count), w the flag word (bit 0: drawn; tag 6's back-face
//!   test sets it); then the face normal (ITOF15, read by tag 6)
//!
//! Which unpack a batch takes is the command list's first entry (qw 340.x): 104 or 112. The line batches
//! (lists starting 72: `batch_program`'s flag-bit-10 list 72, 4, 12, .., 44, 78, 66) are another layout:
//! - +0: the GIF tag tag 4 kicks each clipped segment behind (NLOOP 2 with EOP, the rest of +0)
//! - +1.x: the vertex count (low 15 bits)
//! - +2 on: three quadwords a vertex -- position and UV already floats, the colour ITOF0'd in place by tag 72
//!   (pairs 233-243: the third quadword of each, from +4); a line strip, segment i the vertices i and i + 1
//!
//! Any other list (the skinned mesh's 82) is refused: not these layouts. Every structural fact is checked (counts
//! that fit VU memory, offsets on the vertex stride and inside the batch): a batch that breaks one is refused,
//! never guessed at.

/// VU1 data memory's size in quadwords (addresses wrap).
const QWS: u32 = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tri {
    /// vertex indices into [`Batch::verts`]
    pub v: [u32; 3],
    /// the record's flag word as the chain sent it (bit 0 is tag 6's to set: back faces)
    pub flags: u32,
    /// the face normal (ITOF15 of the record's second quadword)
    pub normal: [f32; 4],
}

/// What a batch draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// an indexed triangle list (tags 104/112)
    Tris,
    /// a line strip (tag 72's batch): segment i joins vertices i and i + 1
    LineStrip,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub kind: Kind,
    /// TOP (quadwords) the batch sat at
    pub top: u32,
    /// tag 112's scaled positions (else tag 104's offset)
    pub scaled: bool,
    pub gif: [u32; 4],
    /// +0: the GIF tag the clip path kicks a clipped polygon behind (a triangle fan: tag 2 copies its .yz to
    /// 112); a line batch's segment tag
    pub gif0: [u32; 4],
    pub verts: Vec<Vertex>,
    pub tris: Vec<Tri>,
}

fn qw(mem: &[u32], a: u32) -> [u32; 4] {
    let i = (a % QWS) as usize * 4;
    [mem[i], mem[i + 1], mem[i + 2], mem[i + 3]]
}
fn itof(w: u32, sh: u32) -> f32 {
    // ITOFn: the word as a signed integer over 2^n (exact for the 16-bit values the unpacks leave)
    (w as i32) as f32 / (1u32 << sh) as f32
}

/// The batch at `top` in VU1 data memory `mem` (words), as VIF1 left it, decoded. `Err` names the check that
/// refused it.
pub fn batch_at(mem: &[u32], top: u32) -> Result<Batch, String> {
    batch_with(mem, top, qw(mem, 340)[0] & 0xFFFF)
}

/// [`batch_at`] with the command list's first entry given (`first`: 104, 112 or 72) -- a replay of the chain
/// alone has no command list in VU memory (the per-frame packet sends it).
pub fn batch_with(mem: &[u32], top: u32, first: u32) -> Result<Batch, String> {
    let scaled = match first {
        104 => false,
        112 => true,
        72 => return lines_at(mem, top),
        t => return Err(format!("the command list starts with {t}, not 104/112/72")),
    };
    let gif = qw(mem, top + 1);
    let h = qw(mem, top + 2);
    let (tri_ofs, count, ntris) = (h[0] & 0xFFFF, h[2] & 0xFFFF, h[3] & 0xFFFF);
    if 4 + 3 * count > QWS || tri_ofs < 4 + 3 * count || tri_ofs + 2 * ntris > QWS {
        return Err(format!("counts that do not fit: {count} vertices, {ntris} triangles at +{tri_ofs}"));
    }
    let kw = qw(mem, top + 3);
    // the positions in VU1's own arithmetic (its MXCSR: the offset's add rounds toward zero), as tags 104/112
    let _rtz = vu::float::hw::Rtz::new();
    let mut verts = Vec::with_capacity(count as usize);
    for v in 0..count {
        let (p, u, c) = (qw(mem, top + 4 + 3 * v), qw(mem, top + 5 + 3 * v), qw(mem, top + 6 + 3 * v));
        let pw = if scaled {
            vu::float::hw::mul4(vu::float::hw::itof4(p, 15), [kw[3]; 4])
        } else {
            vu::float::hw::add4(vu::float::hw::itof4(p, 4), kw)
        };
        let pos = [f32::from_bits(pw[0]), f32::from_bits(pw[1]), f32::from_bits(pw[2])];
        verts.push(Vertex {
            pos,
            normal: [itof(p[3], 15), itof(u[2], 15), itof(u[3], 15)],
            uv: [itof(u[0], 12), itof(u[1], 12)],
            color: c.map(|w| itof(w, 0)),
        });
    }
    let mut tris = Vec::with_capacity(ntris as usize);
    for t in 0..ntris {
        let (r, n) = (qw(mem, top + tri_ofs + 2 * t), qw(mem, top + tri_ofs + 2 * t + 1));
        let mut v = [0u32; 3];
        for (k, &o) in r[..3].iter().enumerate() {
            let o = o & 0xFFFF;
            if o % 3 != 0 || o / 3 >= count {
                return Err(format!("triangle {t}'s vertex offset {o} off the stride or past {count} vertices"));
            }
            v[k] = o / 3;
        }
        tris.push(Tri {
            v,
            flags: r[3],
            normal: n.map(|w| itof(w, 15)),
        });
    }
    Ok(Batch {
        kind: Kind::Tris,
        top,
        scaled,
        gif,
        gif0: qw(mem, top),
        verts,
        tris,
    })
}

/// A line batch (tag 72's layout) at `top`.
fn lines_at(mem: &[u32], top: u32) -> Result<Batch, String> {
    let count = qw(mem, top + 1)[0] & 0x7FFF;
    if 2 + 3 * count > QWS {
        return Err(format!("counts that do not fit: a line strip of {count} vertices"));
    }
    let f = |w: u32| f32::from_bits(w);
    let verts = (0..count)
        .map(|v| {
            let (p, u, c) = (qw(mem, top + 2 + 3 * v), qw(mem, top + 3 + 3 * v), qw(mem, top + 4 + 3 * v));
            Vertex {
                pos: [f(p[0]), f(p[1]), f(p[2])],
                // (a line batch's p.w / u.zw: the floats the chain sent, carried as the normal's slots)
                normal: [f(p[3]), f(u[2]), f(u[3])],
                uv: [f(u[0]), f(u[1])],
                color: c.map(|w| itof(w, 0)),
            }
        })
        .collect();
    Ok(Batch {
        kind: Kind::LineStrip,
        top,
        scaled: false,
        gif: qw(mem, top),
        gif0: qw(mem, top),
        verts,
        tris: vec![],
    })
}

/// (`NATIVE_MESH_CHECK=1`) The hold: each MSCNT launch's batch decoded before the launch ([`check_before`]) and
/// compared with VU memory after it ([`check_after`]) -- the native unpack's converted floats in place. Panics on
/// the first difference; [`check_report`] prints the counts.
pub mod check {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct St {
        pending: Option<(Batch, Vec<u32>)>,
        batches: u64,
        lines: u64,
        verts: u64,
        tris: u64,
        refused: std::collections::BTreeMap<String, u64>,
        launches: u64,
        /// the load-time decode's batches (`set_loaded`), and the live batches found among them / not
        loaded: Option<std::collections::HashSet<u64>>,
        found: u64,
        missing: u64,
    }
    static ST: Mutex<Option<St>> = Mutex::new(None);

    pub fn on() -> bool {
        static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *V.get_or_init(|| std::env::var_os("NATIVE_MESH_CHECK").is_some_and(|v| v != "0"))
    }

    /// Before a launch from pair `pc` (VIF1's MSCNT resumes at 873).
    pub fn check_before(mem: &[u32], top: u32, pc: u32) {
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        s.launches += 1;
        if pc != 873 {
            return;
        }
        match batch_at(mem, top) {
            Ok(b) => {
                // the raw quadwords the unpack converts, for the report on a difference
                let raw = (0..4 + 3 * b.verts.len() as u32).flat_map(|i| qw(mem, top + i)).collect();
                if b.kind == Kind::LineStrip {
                    s.lines += 1;
                }
                s.pending = Some((b, raw));
            }
            Err(why) => {
                let key = why.split(':').next().unwrap_or(&why).to_string();
                *s.refused.entry(key).or_default() += 1;
            }
        }
    }

    /// After the launch: VU memory as the native unpack left it.
    pub fn check_after(mem: &[u32]) {
        let mut g = ST.lock().unwrap();
        let s = g.get_or_insert_with(St::default);
        let Some((b, raw)) = s.pending.take() else { return };
        let first = if b.kind == Kind::LineStrip { 2 } else { 4 };
        for (i, v) in b.verts.iter().enumerate() {
            let i = i as u32;
            let (p, u, c) = (qw(mem, b.top + first + 3 * i), qw(mem, b.top + first + 1 + 3 * i), qw(mem, b.top + first + 2 + 3 * i));
            let got = |w: u32| f32::from_bits(w);
            let want = [
                (v.pos[0], got(p[0])),
                (v.pos[1], got(p[1])),
                (v.pos[2], got(p[2])),
                (v.normal[0], got(p[3])),
                (v.uv[0], got(u[0])),
                (v.uv[1], got(u[1])),
                (v.normal[1], got(u[2])),
                (v.normal[2], got(u[3])),
                (v.color[0], got(c[0])),
                (v.color[1], got(c[1])),
                (v.color[2], got(c[2])),
                (v.color[3], got(c[3])),
            ];
            for (k, (ours, vu)) in want.iter().enumerate() {
                // the decode uses VU1's arithmetic (hw under its MXCSR): bit for bit
                if ours.to_bits() != vu.to_bits() {
                    let o = first as usize + 3 * i as usize + k / 4;
                    panic!(
                        "NATIVE_MESH_CHECK: batch at TOP {} vertex {i} field {k}: decoded {ours} ({:08x}), VU1 {vu} ({:08x}); raw qw {:08x?}",
                        b.top,
                        ours.to_bits(),
                        vu.to_bits(),
                        &raw[4 * o..4 * o + 4]
                    );
                }
            }
        }
        s.batches += 1;
        if let Some(l) = &s.loaded {
            if l.contains(&batch_hash(&b)) {
                s.found += 1;
            } else {
                s.missing += 1;
            }
        }
        s.verts += b.verts.len() as u64;
        s.tris += b.tris.len() as u64;
    }

    /// The load-time decode of every visual of `world` (every view), for the live batches to be found among:
    /// prints what it decoded and refused.
    pub fn set_loaded(world: &gamez::world::World, assets: &gamez::world::Assets) {
        if !on() {
            return;
        }
        let (mut set, mut views, mut batches) = (std::collections::HashSet::new(), 0u64, 0u64);
        let mut refused: std::collections::BTreeMap<String, u64> = Default::default();
        for v in world_visuals(world, assets) {
            let v = v.borrow();
            for k in 0..v.views.len() {
                if v.views[k].is_none() {
                    continue;
                }
                views += 1;
                match decode_view(world, assets, &v, k) {
                    Ok(bs) => {
                        batches += bs.len() as u64;
                        set.extend(bs.iter().map(batch_hash));
                    }
                    Err(e) => *refused.entry(e.split(':').next().unwrap_or(&e).to_string()).or_default() += 1,
                }
            }
        }
        eprintln!("[native] load-time decode: {views} views, {batches} batches ({} distinct); refused {refused:?}", set.len());
        ST.lock().unwrap().get_or_insert_with(St::default).loaded = Some(set);
    }

    /// The counts since the start, printed (stderr).
    pub fn check_report() {
        if !on() {
            return;
        }
        let g = ST.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        eprintln!(
            "[native] mesh check: {} launches, {} batches decoded and equal ({} of them line strips; {} vertices, {} triangles); refused {:?}",
            s.launches, s.batches, s.lines, s.verts, s.tris, s.refused
        );
        if s.loaded.is_some() {
            eprintln!("[native] live batches among the load-time decode's: {} found, {} missing", s.found, s.missing);
        }
    }
}

/// The command list's first entry a visual's batches take (`Frame::batch_program`): 72 for a line visual (flag bit
/// 10: `m_1c` -2), else 112 with scaled positions (flag bit 17), else 104.
pub fn first_tag(flags: u32) -> u32 {
    if flags & (1 << 10) != 0 {
        72
    } else if flags & (1 << 17) != 0 {
        112
    } else {
        104
    }
}

/// (lane r1, R1a) View `view` of visual `v` decoded at load: its geometry chain (`GetChainData`: the head at the
/// view's place, its quadword count, the chain after it -- every quadword through `pkt::frame::mdl_q`, the refs
/// the archive's, a texture's select its block) flattened by `pkt::vif` and replayed through VIF1 with no VU1
/// runs; each launch's batch at TOP decoded with the visual's layout ([`first_tag`]). A mesh visual (a clone's
/// LOD levels, SetMeshBuffer's) is refused: R4's.
pub fn decode_view(world: &gamez::world::World, assets: &gamez::world::Assets, v: &gamez::node::Visual, view: usize) -> Result<Vec<Batch>, String> {
    if v.ty == 1 {
        return Err("a mesh visual (R4)".into());
    }
    let at = v.views.get(view).copied().flatten().ok_or("a view with no buffer")?;
    let id = v.mdl.ok_or("a view with no archive")?;
    let mdl = world.mdls.iter().find(|m| m.id == id).ok_or("the view's archive not loaded")?;
    let hb = mdl.data.get(at..at + 16).ok_or("a head past its archive")?;
    let qwc = u16::from_le_bytes([hb[0], hb[1]]) as usize;
    let chain: Vec<pkt::spr::Q> = (0..qwc)
        .map(|i| pkt::frame::mdl_q(world, assets, mdl, at + 16 + 16 * i).ok_or_else(|| "a chain past its archive".to_string()))
        .collect::<Result<_, _>>()?;
    let words = pkt::vif::stream_full(world, assets, &[chain], None, None).map_err(|e| format!("the chain's stream ({e})"))?;
    let words: Vec<u32> = words.iter().map(|w| w.v().unwrap_or(0)).collect();
    struct Host {
        first: u32,
        out: Vec<Batch>,
        err: Option<String>,
    }
    impl vu::VifHost for Host {
        fn before_launch(&mut self, vu: &mut vu::Vu1, pc: u32) {
            // a geometry batch is an MSCNT resuming the renderer at 873 (every live run ends there: the E bit's
            // delay slot); an MSCAL to another pc is not one
            if pc == 873 && self.err.is_none() {
                match batch_with(&vu.mem, vu.state.top, self.first) {
                    Ok(b) => self.out.push(b),
                    Err(e) => self.err = Some(e),
                }
            }
        }
    }
    let mut vif = vu::Vif1::new();
    vif.no_run = true;
    let mut vu1 = vu::Vu1::new();
    vu1.state.tpc = 873;
    let mut h = Host {
        first: first_tag(v.flags),
        out: vec![],
        err: None,
    };
    vif.feed(&words, &mut vu1, &mut h);
    match h.err {
        Some(e) => Err(e),
        None => Ok(h.out),
    }
}

/// Every distinct visual a world holds (its tree, landmarks, every library's models, the leaked ones), each once.
pub fn world_visuals(world: &gamez::world::World, assets: &gamez::world::Assets) -> Vec<gamez::node::VisRef> {
    fn walk(n: &gamez::node::Node, seen: &mut std::collections::HashSet<*const std::cell::RefCell<gamez::node::Visual>>, out: &mut Vec<gamez::node::VisRef>) {
        for v in &n.visuals {
            if seen.insert(std::rc::Rc::as_ptr(v)) {
                out.push(v.clone());
            }
        }
        for c in &n.children {
            walk(c, seen, out);
        }
    }
    let (mut seen, mut out) = (Default::default(), vec![]);
    walk(&world.tree, &mut seen, &mut out);
    for n in &world.landmarks {
        walk(n, &mut seen, &mut out);
    }
    for l in &assets.libs {
        for m in &l.models {
            walk(&m.node, &mut seen, &mut out);
        }
    }
    for n in &assets.leaked {
        walk(n, &mut seen, &mut out);
    }
    out
}

/// A batch's content as a hash (everything but where in VU memory it sat).
pub fn batch_hash(b: &Batch) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut put = |w: u32| h = (h ^ w as u64).wrapping_mul(0x100_0000_01b3);
    put(b.kind as u32);
    put(b.scaled as u32);
    b.gif.iter().for_each(|&w| put(w));
    for v in &b.verts {
        v.pos.iter().chain(&v.normal).chain(&v.uv).chain(&v.color).for_each(|f| put(f.to_bits()));
    }
    for t in &b.tris {
        t.v.iter().for_each(|&w| put(w));
        put(t.flags);
        t.normal.iter().for_each(|f| put(f.to_bits()));
    }
    h
}

/// (lane r1, R4) The skinned mesh's batch as the continuation after its last bone leaves it
/// (`vu::native::vu1::skin::resume`, pairs 1663-1681, then tag 102, 1477-1507): the launch at 1656 whose last
/// bone's flags (`vi05`) have bit 2. The bones ran on VU1 into the blend buffer at 37.x (two quadwords a vertex:
/// position, normal); the triangle batch at TOP has the standard layout's +0..+2 and, per vertex, its UV
/// (+4 + 3k + 1, ITOF12). Vertex k (`vi09` of them: the first bone's count) is the buffer's position with w the
/// normal's x, the UV with zw the normal's y (`addy.z`: 0 + y) and z (`mulz.w`: 1 x z), and qw 338's colour --
/// computed here in VU1's arithmetic (`hw`), so the bits are VU1's. Each triangle record's normal is tag 102's:
/// the cross product of the edges from its second vertex (OPMULA/OPMSUB), FTOI15 -- and tag 6's ITOF15 of it.
pub fn skin_batch(mem: &[u32], vi: &[u32; 16], top: u32) -> Result<Batch, String> {
    use vu::float::hw;
    if vi[5] & 4 == 0 {
        return Err("not the last bone".into());
    }
    let _rtz = hw::Rtz::new();
    let n = vi[9] & 0xFFFF;
    if n == 0 || n * 3 + 4 > QWS {
        return Err(format!("vertex count {n}"));
    }
    let b37 = qw(mem, 37)[0] & 0xFFFF;
    let v0 = [0u32, 0, 0, 0x3F80_0000];
    let f = |u: u32| f32::from_bits(u);
    let mut verts = Vec::with_capacity(n as usize);
    for k in 0..n {
        let p = qw(mem, b37 + 2 * k);
        let nr = qw(mem, b37 + 2 * k + 1);
        let uv = hw::itof4(qw(mem, top + 4 + 3 * k + 1), 12);
        let nz = hw::mul4(v0, [nr[2]; 4])[3]; // 1670 mulz.w vf30, vf00, vf30z
        let ny = hw::add4(v0, [nr[1]; 4])[2]; // 1671 addy.z vf30, vf00, vf30y
        let c = qw(mem, 338);
        verts.push(Vertex {
            pos: [f(p[0]), f(p[1]), f(p[2])],
            normal: [f(nr[0]), f(ny), f(nz)],
            uv: [f(uv[0]), f(uv[1])],
            color: c.map(f),
        });
    }
    let h = qw(mem, top + 2);
    let (off, nt) = (h[0] & 0xFFFF, h[3] & 0xFFFF);
    if nt == 0 || off < 4 || off + 2 * nt > QWS {
        return Err(format!("triangle records at +{off}, {nt}"));
    }
    let pos = |i: u32| -> [u32; 4] {
        let v = &verts[i as usize];
        [v.pos[0].to_bits(), v.pos[1].to_bits(), v.pos[2].to_bits(), v.normal[0].to_bits()]
    };
    let mut tris = Vec::with_capacity(nt as usize);
    for j in 0..nt {
        let r = qw(mem, top + off + 2 * j);
        let mut vs = [0u32; 3];
        for (k, s) in vs.iter_mut().enumerate() {
            let o = r[k] & 0xFFFF;
            if o % 3 != 0 || o / 3 >= n {
                return Err(format!("record {j}: vertex offset {o}"));
            }
            *s = o / 3;
        }
        // 1493/1494 the edges from the second vertex; 1498/1499 OPMULA, OPMSUB; 1503 FTOI15
        let (a, b, c) = (pos(vs[0]), pos(vs[1]), pos(vs[2]));
        let e26 = hw::sub4(a, b);
        let e28 = hw::sub4(c, b);
        let acc = hw::mul4([e28[1], e28[2], e28[0], 0], [e26[2], e26[0], e26[1], 0]);
        let x = hw::msub4(acc, [e26[1], e26[2], e26[0], 0], [e28[2], e28[0], e28[1], 0]);
        let ni = hw::ftoi4(x, 15);
        let nf = hw::itof4([ni[0], ni[1], ni[2], 0], 15);
        tris.push(Tri { v: vs, flags: r[3], normal: [f(nf[0]), f(nf[1]), f(nf[2]), f(nf[3])] });
    }
    Ok(Batch { kind: Kind::Tris, top, scaled: false, gif: qw(mem, top + 1), gif0: qw(mem, top), verts, tris })
}
