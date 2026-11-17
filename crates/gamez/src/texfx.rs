//! The texture effects (vis_texfx.cpp, OVL1 0x3BFB60-0x3C0CEF): `CTextureFXManager` and its
//! `CTextureFX`s -- a visual's UVs scrolled in place, in the model's own buffer
//! ([`crate::vis::Mdl::data`]), a triangle at a time.
//!
//! LoadWorld (node_saveload.cpp) reads the map's `TextureScroll_Object` bands (model name, node
//! name, du, dv: 0x208 bytes each) and starts one effect per visual of the named node's tree
//! (`CNode::ScrollTexture(0, du, dv, true, -1)`: up to the first mesh visual of each node). The
//! scheduler's "Update visual effects" task (`CNode::VisualEffectsTick`) ticks them with its dt;
//! the dt is the simulation's, taken from the record.

use crate::node::{Node, VisRef};
use crate::vis::Mdl;

/// `uvlimit` (vis_texfx.cpp's global).
pub const UV_LIMIT: i16 = 0x5000;

/// One `CTextureFX`.
#[derive(Clone, Debug)]
pub struct Effect {
    pub u: f32,
    pub v: f32,
    pub frac_u: f32,
    pub frac_v: f32,
    pub visual: VisRef,
    pub view: u16,
    /// 1 runs on the tick, 2 only when scrolled.
    pub ty: u8,
    /// The frame it last ran on (`(u8)zVid.frameNumber`).
    pub frame: u8,
    pub id: u8,
    pub stopped: bool,
    pub head: bool,
    pub tail: bool,
}

/// `CTextureFXManager`: the effects running, in the order they were added.
#[derive(Clone, Debug, Default)]
pub struct Manager {
    pub effects: Vec<Effect>,
    pub next_id: i32,
}

impl Manager {
    /// `Add(u, v, tick, visual, node, id)`: a visual's effect started, or restarted (an old one
    /// keeps its group); the group given back. `node` none: view 0.
    pub fn add(&mut self, u: f32, v: f32, tick: bool, visual: &VisRef, view: Option<u16>, mut id: i32) -> i32 {
        let k = match self.effects.iter().position(|e| std::rc::Rc::ptr_eq(&e.visual, visual)) {
            Some(k) => {
                id = self.effects[k].id as i32;
                k
            }
            None => {
                if id < 0 {
                    self.next_id += 1;
                    id = self.next_id - 1;
                }
                // a new effect: the constructor's flags, a frame the pool's memory held (0 here)
                self.effects.push(Effect {
                    u: 0.0,
                    v: 0.0,
                    frac_u: 0.0,
                    frac_v: 0.0,
                    visual: visual.clone(),
                    view: 0,
                    ty: 0,
                    frame: 0,
                    id: id as u8,
                    stopped: false,
                    head: false,
                    tail: false,
                });
                self.effects.len() - 1
            }
        };
        let e = &mut self.effects[k];
        // InitScrollTexture: SetSpeed, the fraction cleared, the visual and view, the type
        e.u = u;
        e.v = v;
        e.stopped = u.abs() <= 1e-5 && v.abs() <= 1e-5;
        e.frac_u = 0.0;
        e.frac_v = 0.0;
        e.visual = visual.clone();
        e.view = view.unwrap_or(0);
        e.ty = if tick { 1 } else { 2 };
        id
    }

    /// `CNode::ScrollTexture(node, u, v, b, index)` over a tree: each visual of a node until its
    /// first mesh visual (which ends that node's walk and its children's), then the children.
    pub fn scroll_node(&mut self, n: &Node, u: f32, v: f32, b: bool, mut index: i32) -> i32 {
        for vis in &n.visuals {
            if vis.borrow().ty == 1 {
                return index;
            }
            index = self.add(u, v, b, vis, None, index);
        }
        for c in &n.children {
            index = self.scroll_node(c, u, v, b, index);
        }
        index
    }

    /// `Tick(dt)`: every ticking, moving effect not yet run this frame scrolled by its speed times
    /// dt. (effects scrolled, effects refused: a view the visual has no buffer for).
    pub fn tick(&mut self, mdls: &mut [Mdl], dt: f32, frame_number: u32) -> (usize, usize) {
        let (mut n, mut refused) = (0, 0);
        for e in self.effects.iter_mut() {
            if e.ty == 1 && !e.stopped && frame_number as u8 != e.frame {
                e.frame = frame_number as u8;
                let (du, dv) = (e.u * dt, e.v * dt);
                match e.scroll(mdls, du, dv) {
                    Some(()) => n += 1,
                    None => refused += 1,
                }
            }
        }
        (n, refused)
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// `CVisData`'s cursor over a view's select block (vis_data.cpp): the selects from `cur` to `end`
/// (inclusive), each mesh select's (kinds 2 and 10) triangles' corners in turn.
struct Cursor {
    cur: usize,
    end: usize,
    index: u32,
    first: u32,
    last: u32,
    /// The mesh's vertex 0 and its index list (positions in the archive's data).
    verts: usize,
    indices: usize,
    vertex: usize,
}

impl Cursor {
    /// `SearchVertex(false)`: from the select at `cur` to the mesh select holding the vertex
    /// index, its first vertex (the mesh's vertex 0) and its index list found.
    fn search(&mut self, z: &Mdl) -> Option<bool> {
        while self.cur <= self.end {
            let kind = *z.data.get(self.cur + 2)?;
            if kind == 2 || kind == 10 {
                let block = *z.relocated.get(&(self.cur + 4))?;
                let p = block.checked_add(u32_at(&z.data, self.cur + 4)? as usize)?;
                let nv = u32_at(&z.data, p + 0x30)?;
                let nt = u32_at(&z.data, p + 0x34)?;
                self.first = self.last;
                self.last += nt * 3;
                if self.first >= self.index && self.index < self.last {
                    self.verts = p + 0x50;
                    self.vertex = self.verts;
                    self.indices = self.verts + 16 * nv as usize + 8;
                    for _ in 0..self.index.saturating_sub(self.first) {
                        if self.indices & 3 == 3 {
                            self.indices += 1;
                        }
                        self.indices += 1;
                    }
                    return Some(true);
                }
            }
            self.cur += 16;
        }
        Some(false)
    }

    /// `NextVertex(1)`.
    fn next(&mut self, z: &Mdl) -> Option<bool> {
        self.index += 1;
        if self.index >= self.last {
            self.cur += 16;
            return self.search(z);
        }
        self.indices += 1;
        if self.indices & 3 == 3 {
            self.indices += 1;
        }
        let i = *z.data.get(self.indices)? as usize / 3;
        self.vertex = self.verts + 16 * i;
        Some(true)
    }
}

impl Effect {
    /// `CTextureFX::ScrollTexture(du, dv, head, tail)`: the moves in 1/4096ths; when either is
    /// whole, each triangle's three corners moved (a vertex once per corner it is) and kept in
    /// range by `LimitUVs`; the fraction too small to move kept for the next tick.
    pub fn scroll(&mut self, mdls: &mut [Mdl], du: f32, dv: f32) -> Option<()> {
        let u = (4096.0 * (du + self.frac_u)) as i32 as i16;
        let v = (4096.0 * (dv + self.frac_v)) as i32 as i16;
        let mut result = Some(());
        if u != 0 || v != 0 {
            result = (|| {
                let vis = self.visual.borrow();
                let z = mdls.iter_mut().find(|m| Some(m.id) == vis.mdl)?;
                let head = (*vis.views.get(self.view as usize)?)?;
                let count = u16_at(&z.data, head)? as usize;
                let (cur, end) = if self.tail {
                    (head + 16 * u16_at(&z.data, head + 12)? as usize + 16, head + 16 * u16_at(&z.data, head + 14)? as usize)
                } else if self.head {
                    (head + 16, head + 16 * (count - u16_at(&z.data, head + 14)? as usize))
                } else {
                    (head + 16, head + 16 * count)
                };
                let mut c = Cursor { cur, end, index: 0, first: 0, last: 0, verts: 0, indices: 0, vertex: 0 };
                if !c.search(z)? {
                    return Some(());
                }
                loop {
                    let mut corners = [0usize; 3];
                    for (k, at) in corners.iter_mut().enumerate() {
                        if k > 0 && !c.next(z)? {
                            return Some(());
                        }
                        *at = c.vertex + 8;
                        let a = z.data.get_mut(*at..*at + 4)?;
                        let su = i16::from_le_bytes([a[0], a[1]]).wrapping_add(u);
                        let sv = i16::from_le_bytes([a[2], a[3]]).wrapping_add(v);
                        a[0..2].copy_from_slice(&su.to_le_bytes());
                        a[2..4].copy_from_slice(&sv.to_le_bytes());
                    }
                    limit_uvs(&mut z.data, corners);
                    if !c.next(z)? {
                        return Some(());
                    }
                }
            })();
        }
        if du != 0.0 && u == 0 {
            self.frac_u += du;
        } else {
            self.frac_u = 0.0;
        }
        if dv != 0.0 && v == 0 {
            self.frac_v += dv;
        } else {
            self.frac_v = 0.0;
        }
        result
    }
}

/// `LimitUVs(a, b, c)`: a triangle's UVs moved back a whole wrap together, an axis at a time,
/// wherever a corner has run past it -- a, then b, then c.
fn limit_uvs(data: &mut [u8], at: [usize; 3]) {
    let get = |d: &[u8], p: usize, k: usize| i16::from_le_bytes([d[p + 2 * k], d[p + 2 * k + 1]]);
    for corner in 0..3 {
        for axis in 0..2 {
            let x = get(data, at[corner], axis);
            let delta = if x >= UV_LIMIT {
                -UV_LIMIT
            } else if x <= -UV_LIMIT {
                UV_LIMIT
            } else {
                continue;
            };
            for &p in &at {
                let y = get(data, p, axis).wrapping_add(delta);
                data[p + 2 * axis..p + 2 * axis + 2].copy_from_slice(&y.to_le_bytes());
            }
        }
    }
}

/// `find_node(node, name)` (node_saveload.cpp): the node or the first of its tree (preorder) of
/// the name, any case.
pub fn find_node<'a>(n: &'a Node, name: &[u8]) -> Option<&'a Node> {
    if n.name.eq_ignore_ascii_case(name) {
        return Some(n);
    }
    n.children.iter().find_map(|c| find_node(c, name))
}

/// A visual's mesh select `k` of view `view` (the selects from the view's head on, mesh selects --
/// kinds 2 and 10 -- counted in order, as `CVisData::SelectVertexStrips`'s walk meets them): its
/// vertex array (16 bytes a vertex, from 0x50 into the mesh's data) overwritten with `bytes`, whose
/// length must be the mesh's own count. The water ripples' record (`[ms] Wv`: CWaterRippleManager::
/// Ripple and CWaterRipple::Flatten rewrite positions and normals in place) -- tick state.
pub fn write_mesh_vertices(mdls: &mut [Mdl], vis: &crate::node::VisRef, view: usize, k: usize, bytes: &[u8]) -> Option<()> {
    let v = vis.borrow();
    let z = mdls.iter_mut().find(|m| Some(m.id) == v.mdl)?;
    let head = (*v.views.get(view)?)?;
    let count = u16_at(&z.data, head)? as usize;
    let mut seen = 0;
    let mut cur = head + 16;
    while cur <= head + 16 * count {
        let kind = *z.data.get(cur + 2)?;
        if kind == 2 || kind == 10 {
            if seen == k {
                let block = *z.relocated.get(&(cur + 4))?;
                let p = block.checked_add(u32_at(&z.data, cur + 4)? as usize)?;
                let nv = u32_at(&z.data, p + 0x30)? as usize;
                if bytes.len() != 16 * nv {
                    return None;
                }
                z.data.get_mut(p + 0x50..p + 0x50 + 16 * nv)?.copy_from_slice(bytes);
                return Some(());
            }
            seen += 1;
        }
        cur += 16;
    }
    None
}

/// `CVisData::SelectVertexStrips(vis, view, 0)` then `NextVertex()` to the end, as places in the
/// visual's archive: the archive's index in `mdls`, and per mesh select (kinds 2 and 10, in the
/// block's order) the strip's origin (`m_14`: three floats at the mesh data's 0x38), its vertex
/// array (16 bytes a vertex at 0x50) and its vertex count (`m_numVerts`, the MESH's word at 0x30).
/// The water ripples' walk (CWaterRippleManager::Ripple, CWaterRipple::SetLevel).
pub fn mesh_strips(mdls: &[Mdl], vis: &VisRef, view: usize) -> Option<(usize, Vec<(usize, usize, usize)>)> {
    let v = vis.borrow();
    let zi = mdls.iter().position(|m| Some(m.id) == v.mdl)?;
    let z = &mdls[zi];
    let head = (*v.views.get(view)?)?;
    let count = u16_at(&z.data, head)? as usize;
    let mut out = vec![];
    let mut cur = head + 16;
    while cur <= head + 16 * count {
        let kind = *z.data.get(cur + 2)?;
        if kind == 2 || kind == 10 {
            let block = *z.relocated.get(&(cur + 4))?;
            let p = block.checked_add(u32_at(&z.data, cur + 4)? as usize)?;
            let nv = u32_at(&z.data, p + 0x30)? as usize;
            if z.data.len() < p + 0x50 + 16 * nv {
                return None;
            }
            out.push((p + 0x38, p + 0x50, nv));
        }
        cur += 16;
    }
    Some((zi, out))
}
