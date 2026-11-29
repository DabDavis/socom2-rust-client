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
//! Which unpack a batch takes is the command list's first entry (qw 340.x): 104 or 112. Any other list (the
//! line batches' 72, the skinned mesh's 82) is refused: not this layout. Every structural fact is checked (counts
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

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// TOP (quadwords) the batch sat at
    pub top: u32,
    /// tag 112's scaled positions (else tag 104's offset)
    pub scaled: bool,
    pub gif: [u32; 4],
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
    let scaled = match qw(mem, 340)[0] & 0xFFFF {
        104 => false,
        112 => true,
        t => return Err(format!("the command list starts with {t}, not 104/112")),
    };
    let gif = qw(mem, top + 1);
    let h = qw(mem, top + 2);
    let (tri_ofs, count, ntris) = (h[0] & 0xFFFF, h[2] & 0xFFFF, h[3] & 0xFFFF);
    if 4 + 3 * count > QWS || tri_ofs < 4 + 3 * count || tri_ofs + 2 * ntris > QWS {
        return Err(format!("counts that do not fit: {count} vertices, {ntris} triangles at +{tri_ofs}"));
    }
    let k = qw(mem, top + 3).map(f32::from_bits);
    let mut verts = Vec::with_capacity(count as usize);
    for v in 0..count {
        let (p, u, c) = (qw(mem, top + 4 + 3 * v), qw(mem, top + 5 + 3 * v), qw(mem, top + 6 + 3 * v));
        let pos = if scaled {
            [itof(p[0], 15) * k[3], itof(p[1], 15) * k[3], itof(p[2], 15) * k[3]]
        } else {
            [itof(p[0], 4) + k[0], itof(p[1], 4) + k[1], itof(p[2], 4) + k[2]]
        };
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
        top,
        scaled,
        gif,
        verts,
        tris,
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
        verts: u64,
        tris: u64,
        refused: std::collections::BTreeMap<String, u64>,
        launches: u64,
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
        for (i, v) in b.verts.iter().enumerate() {
            let i = i as u32;
            let (p, u, c) = (qw(mem, b.top + 4 + 3 * i), qw(mem, b.top + 5 + 3 * i), qw(mem, b.top + 6 + 3 * i));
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
                // the offset's add rounds toward zero on VU1 (round to nearest here): one ulp apart at most
                let ulps = (ours.to_bits() as i64 - vu.to_bits() as i64).abs();
                if ulps > 1 {
                    let o = 4 + 3 * i as usize + k / 4;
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
        s.verts += b.verts.len() as u64;
        s.tris += b.tris.len() as u64;
    }

    /// The counts since the start, printed (stderr).
    pub fn check_report() {
        if !on() {
            return;
        }
        let g = ST.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        eprintln!(
            "[native] mesh check: {} launches, {} batches decoded and equal ({} vertices, {} triangles); refused {:?}",
            s.launches, s.batches, s.verts, s.tris, s.refused
        );
    }
}
