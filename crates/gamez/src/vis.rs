//! A model's visuals given their VU buffers: `hookupVisuals` and `hookupMesh`
//! (znode/vis_load.cpp), `CVisual::SetBuffer` and `CMesh::SetMeshTextureSelects`
//! (vis_main.cpp, vis_mesh.cpp), `CNode::DeleteVisual` (node_main.cpp).
//!
//! A library's `_MDL.ZED` (and the map's `WORL_MDL.ZED` for "worldmodel") holds
//! a key per model of its name -- its block, read in place -- whose children name
//! each visual's buffer: `N<node>_I<instance>_V<visual>`, its lit form `..._L`,
//! failing both `N<node>_<visual>`, each holding a u32 offset into the block. The
//! node number counts the nodes with visuals (or bit 18, visuals before export)
//! in preorder, from 0, skipping instances. A visual no key holds is dropped. A
//! mesh model's block is instead its `MESH_<name>` key, its selects at the offset
//! `MESH_<name>_START` holds, its matrix count `mtx_count`.
//!
//! A buffer starts with a head quadword (u16 count, the done byte at 2, the owner
//! at word 2) and `count` selects, a kind byte at 2 and a word at 4. The first
//! `SetBuffer` of a head makes it ready, **in the archive's buffer**, which this
//! models as a mutable copy of the data ([`Mdl`]): a texture name (6) resolved to
//! the texture (5) when one is loaded, the select before a blend list (3) one
//! shorter, a blend list under a texture copied out (8) or made absolute, the
//! references (1, 2, 4, 7) made absolute by the block's address -- here, left as
//! block offsets and listed in [`Mdl::relocated`].
//!
//! Refused (`None`), where the game would read or write what the data does not
//! describe: a view index past the views (the instance walk's reset can give
//! one), a visual dropped twice (the second `DeleteVisual` releases a deleted
//! visual), a texture handle's select (5) with no texture before it (its word,
//! a console pointer, dereferenced), a blend list of 0 entries under a texture
//! (the copy's do-while runs 65,536 times), `MESH_<name>_START` unread.

use crate::node::{F_HAS_MESH, Node, TYPE_INSTANCE, Visual};
use crate::zar::{Fetched, Key, Zar};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The textures a select's name resolves against (`CWorld::GetTexHandle`).
pub trait Textures {
    /// A loaded texture's id by name (any case), if there is one.
    fn find(&self, name: &[u8]) -> Option<u32>;
}

/// None loaded (the oracle's op 13).
pub struct NoTextures;
impl Textures for NoTextures {
    fn find(&self, _: &[u8]) -> Option<u32> {
        None
    }
}

/// The texture the game falls back on for a name it does not have.
pub const NULL_TEXTURE: &[u8] = b"null_xmas.bmp";

/// A mesh model's `hookupMesh`.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshHook {
    /// `m_numMatrices`: `mtx_count`.
    pub matrices: u32,
    /// The `MESH_<name>` key's data, its position in the archive's data.
    pub block: usize,
    /// The level of detail's head (`block + MESH_<name>_START`).
    pub head: usize,
}

/// An `_MDL.ZED` as the hookups leave it: the archive and its data, edited.
pub struct Mdl {
    /// What this archive is to its caller (a visual's [`crate::node::Visual::mdl`]).
    pub id: usize,
    pub zar: Zar,
    pub data: Vec<u8>,
    /// Select words made absolute, each by the block whose address the game added.
    pub relocated: HashMap<usize, usize>,
    /// Heads made ready, each with its owner (the block).
    pub owner: HashMap<usize, usize>,
    /// Selects resolved to a texture (kind 5), the texture's id.
    pub textured: HashMap<usize, u32>,
    /// Blend lists copied out (kind 8): the select's position, the copy.
    pub blends: HashMap<usize, Vec<u8>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// What an instance's counterpart gained in the instance walk (op 14's): the
/// model's instance by its place in the model's list, the node by name in it
/// (`FindChild(name, deep)`, or the instance itself), its view id, lit.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceView {
    pub instance: usize,
    pub node: Vec<u8>,
    pub vid: i16,
    pub lit: bool,
}

struct Walk<'a> {
    key: Key,
    block: usize,
    node_index: i32,
    instances: usize,
    force: bool,
    model_is_mesh: bool,
    tex: &'a dyn Textures,
    out: Vec<InstanceView>,
}

impl Mdl {
    pub fn new(zar: Zar) -> Mdl {
        let data = zar.data().to_vec();
        Mdl {
            id: 0,
            zar,
            data,
            relocated: HashMap::new(),
            owner: HashMap::new(),
            textured: HashMap::new(),
            blends: HashMap::new(),
        }
    }

    /// `CZAR::OpenKey(name)` off the root: `FindKey`.
    pub fn key(&self, name: &[u8]) -> Option<&Key> {
        self.zar.root.find(name)
    }

    /// The bytes of a head and its selects as they stand: (count + 1) quadwords.
    pub fn head(&self, at: usize) -> Option<&[u8]> {
        let n = u16_at(&self.data, at)? as usize;
        self.data.get(at..at + 16 * (n + 1))
    }

    /// A C string in the data.
    fn cstr(&self, at: usize) -> Option<&[u8]> {
        let rest = self.data.get(at..)?;
        Some(&rest[..rest.iter().position(|&c| c == 0)?])
    }

    fn find_texture(&self, tex: &dyn Textures, at: usize) -> Option<u32> {
        let name = self.cstr(at)?;
        tex.find(name).or_else(|| tex.find(NULL_TEXTURE))
    }

    /// `CVisual::SetBuffer(buf, vid, block)`: the view's head, made ready once (the
    /// textures its names resolve to listed on the visual then).
    fn set_buffer(&mut self, v: &mut Visual, head: usize, vid: usize, block: usize, tex: &dyn Textures) -> Option<()> {
        *v.views.get_mut(vid)? = Some(head);
        v.mdl = Some(self.id);
        if *self.data.get(head + 2)? != 0 {
            return Some(());
        }
        self.owner.insert(head, block);
        let n = u16_at(&self.data, head)? as usize;
        let mut t: Option<u32> = None;
        for i in 0..n {
            let p = head + 16 * (i + 1);
            let kind = *self.data.get(p + 2)?;
            let word = u32_at(&self.data, p + 4)? as usize;
            match kind {
                6 => {
                    t = self.find_texture(tex, block.checked_add(word)?);
                    if let Some(id) = t {
                        if !v.textures.contains(&id) {
                            v.textures.push(id);
                        }
                        // the select becomes the texture's VU reference (the console's pointers: the id here)
                        let q = self.data.get_mut(p..p + 16)?;
                        q.fill(0);
                        q[2] = 5;
                        q[4..8].copy_from_slice(&id.to_le_bytes());
                        self.textured.insert(p, id);
                    }
                    if *self.data.get(p + 16 + 2)? == 3 {
                        let c = u16_at(&self.data, p)?.wrapping_sub(1);
                        self.data[p..p + 2].copy_from_slice(&c.to_le_bytes());
                    }
                }
                5 => {
                    if t.is_none() {
                        t = Some(*self.textured.get(&p)?); // a disc handle: refused
                    }
                }
                3 => {
                    if t.is_some() {
                        let k = u16_at(&self.data, p)? as usize;
                        if u16_at(&self.data, p + 12)? != 0 {
                            if k == 0 {
                                return None;
                            }
                            let from = block.checked_add(word)?;
                            let copy = self.data.get(from..from + 16 * k)?.to_vec();
                            self.blends.insert(p, copy);
                            self.data[p + 2] = 8;
                        } else {
                            self.relocated.insert(p + 4, block);
                        }
                    }
                }
                1 | 2 | 4 | 7 => {
                    self.relocated.insert(p + 4, block);
                }
                _ => {}
            }
        }
        // the detail layers' texture names resolved in their own block (the visual's), once: the
        // first layer's m_6 set after; each entry's texture word holds the id then
        // ([`crate::node::Visual::detail_tex`] which entries found one)
        if let crate::node::Details::Read { count, block: layers } = &v.details
            && layers.get(6..8) == Some(&[0, 0])
        {
            let (count, mut layers) = (*count as usize, layers.clone());
            let mut found = vec![];
            let mut at = 16 * count;
            for l in 0..count {
                let n = u16_at(&layers, 16 * l + 4)?;
                for _ in 0..n {
                    let off = u32_at(&layers, at)? as usize;
                    let t = self.find_texture(tex, block.checked_add(off)?);
                    layers[at..at + 4].copy_from_slice(&t.unwrap_or(0).to_le_bytes());
                    found.push(t);
                    at += 12;
                }
            }
            layers[6] = 1;
            v.details = crate::node::Details::Read {
                count: count as u32,
                block: layers,
            };
            v.detail_tex = found;
        }
        self.data[head + 2] = 1;
        Some(())
    }

    /// `hookupVisuals(zar, model)`, a library model with `instances` instances
    /// (its `m_list`) and its force-export byte: `None` where refused, else what
    /// each instance's counterpart gained.
    pub fn hookup(&mut self, model: &mut Node, instances: usize, force: bool, tex: &dyn Textures) -> Option<Vec<InstanceView>> {
        if model.is_mesh() {
            self.hookup_mesh(model, tex)?;
            return Some(vec![]);
        }
        let Some(key) = self.key(&model.name).cloned() else {
            return Some(vec![]);
        };
        let Some(block) = self.zar.fetch_lip(&key) else {
            return Some(vec![]);
        };
        let model_is_mesh = model.is_mesh();
        let mut w = Walk {
            key,
            block,
            node_index: -1,
            instances,
            force,
            model_is_mesh,
            tex,
            out: vec![],
        };
        self.walk(&mut w, model, 0)?;
        Some(w.out)
    }

    fn fetch_off(&self, w: &Walk, name: &str, off: &mut u32) -> bool {
        match w.key.find(name.as_bytes()).map(|k| self.zar.fetch_size(k, 4)) {
            Some(Fetched::Read(b)) => {
                *off = u32::from_le_bytes(b.try_into().unwrap());
                true
            }
            Some(Fetched::Unread) => true, // the offset kept from the last read
            _ => false,
        }
    }

    fn walk(&mut self, w: &mut Walk, node: &mut Node, depth: u32) -> Option<bool> {
        if depth > 64 {
            return None;
        }
        let mut result = false;
        if !node.visuals.is_empty() || node.flags() >> 18 & 1 != 0 {
            w.node_index += 1;
        }
        let ni = w.node_index;
        let mut off = 0u32;
        let mut drop: Vec<usize> = vec![];
        let mut i: i32 = 0;
        for k in 0..w.instances {
            let mut iv = InstanceView {
                instance: k,
                node: node.name.clone(),
                vid: i as i16,
                lit: false,
            };
            for j in 0..node.visuals.len() {
                let vis = Rc::clone(&node.visuals[j]);
                let mut vis = vis.borrow_mut();
                vis.views.push(None);
                let name = format!("N{ni:03}_I{i:03}_V{j:02}");
                let mut ok = self.fetch_off(w, &format!("{name}_L"), &mut off);
                if ok {
                    iv.lit = true;
                } else {
                    ok = self.fetch_off(w, &name, &mut off);
                }
                if !ok {
                    i = 0;
                    iv.vid = 0;
                    if vis.views.len() > 1 {
                        vis.views.pop();
                    }
                    ok = self.fetch_off(w, &format!("N{ni:03}_{j:03}"), &mut off);
                }
                if !ok {
                    drop.push(j);
                } else {
                    let head = w.block.checked_add(off as usize)?;
                    self.set_buffer(&mut vis, head, i as usize, w.block, w.tex)?;
                    result = true;
                }
            }
            w.out.push(iv);
            i += 1;
        }
        if w.instances == 0 || w.force || w.model_is_mesh {
            let mut lit = false;
            for j in 0..node.visuals.len() {
                let vis = Rc::clone(&node.visuals[j]);
                let mut vis = vis.borrow_mut();
                vis.views.push(None);
                let name = format!("N{ni:03}_I000_V{j:02}");
                let mut ok = self.fetch_off(w, &format!("{name}_L"), &mut off);
                if ok {
                    lit = true;
                } else {
                    ok = self.fetch_off(w, &name, &mut off);
                }
                if !ok {
                    let name = format!("N{ni:03}_{j:03}");
                    ok = self.fetch_off(w, &format!("{name}_L"), &mut off);
                    if ok {
                        lit = true;
                    } else {
                        ok = self.fetch_off(w, &name, &mut off);
                    }
                    if !ok {
                        drop.push(j);
                        continue;
                    }
                }
                let head = w.block.checked_add(off as usize)?;
                self.set_buffer(&mut vis, head, 0, w.block, w.tex)?;
                result = true;
            }
            if lit {
                node.set_flags(node.flags() | crate::node::F_DYNAMIC_LIGHT);
            }
        }
        if !drop.is_empty() {
            let set: HashSet<usize> = drop.iter().copied().collect();
            if set.len() != drop.len() {
                return None;
            }
            // DeleteVisual(v, true) in the drop list's order: off the list, a reference
            // given back, and only a visual no other node holds deleted -- the mesh flag
            // then made again from the visuals left (a copy's visual stays, the flag too)
            let gone: Vec<Rc<std::cell::RefCell<Visual>>> = drop.iter().map(|&j| Rc::clone(&node.visuals[j])).collect();
            for v in gone {
                node.visuals.retain(|x| !Rc::ptr_eq(x, &v));
                if Rc::strong_count(&v) == 1 {
                    let mesh = node.visuals.iter().any(|v| v.borrow().ty == 1);
                    node.set_flags(if mesh {
                        node.flags() | F_HAS_MESH
                    } else {
                        node.flags() & !F_HAS_MESH
                    });
                }
            }
        }
        for c in node.children.iter_mut() {
            if c.ty() != TYPE_INSTANCE && self.walk(w, c, depth + 1)? {
                result = true;
            }
        }
        Some(result)
    }

    /// `hookupMesh`.
    fn hookup_mesh(&mut self, model: &mut Node, tex: &dyn Textures) -> Option<()> {
        let name = [b"MESH_", &model.name[..]].concat();
        let Some(key) = self.key(&name).cloned() else { return Some(()) };
        let Some(block) = self.zar.fetch_lip(&key) else { return Some(()) };
        let start = match key.find(&[&name[..], b"_START"].concat()).map(|k| self.zar.fetch_size(k, 4)) {
            Some(Fetched::Read(b)) => i32::from_le_bytes(b.try_into().unwrap()),
            _ => return None,
        };
        let matrices = match key.find(b"mtx_count").map(|k| self.zar.fetch_size(k, 4)) {
            Some(Fetched::Read(b)) => u32::from_le_bytes(b.try_into().unwrap()),
            _ => 0,
        };
        model.visuals[0].borrow_mut().views.push(None);
        model.visuals[0].borrow_mut().mdl = Some(self.id);
        let head = usize::try_from(block as i64 + start as i64).ok()?;
        // SetMeshTextureSelects: once, the names resolved (no shortening here)
        if *self.data.get(head + 2)? == 0 {
            self.data[head + 2] = 1;
            let n = u16_at(&self.data, head)? as usize;
            for i in 0..n {
                let p = head + 16 * (i + 1);
                if *self.data.get(p + 2)? == 6 {
                    let word = u32_at(&self.data, p + 4)? as usize;
                    if let Some(id) = self.find_texture(tex, block.checked_add(word)?) {
                        let mut v = model.visuals[0].borrow_mut();
                        if !v.textures.contains(&id) {
                            v.textures.push(id);
                        }
                        let q = &mut self.data[p..p + 16];
                        q.fill(0);
                        q[2] = 5;
                        q[4..8].copy_from_slice(&id.to_le_bytes());
                        self.textured.insert(p, id);
                    }
                }
            }
        }
        model.mesh = Some(MeshHook { matrices, block, head });
        Some(())
    }
}
