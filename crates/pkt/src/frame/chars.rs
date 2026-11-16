//! The characters in RenderWorld's frame (zrender/zrndr_pipe.cpp): `RenderMesh` (a skinned mesh's
//! node tree -- the palette written, the levels of detail by range, the mesh visual drawn),
//! `SaveDelayedNode` and `RenderDelayedNodes` (what hangs off a bone: the gear, the eyes), the
//! character sets' `TestFOV` (node_world.cpp), and a cloned mesh's chain as `SetMeshBuffer` left its
//! copy.
//!
//! **Refused**: a bone whose matrix this side does not know ([`Node::unknown`]: the creation pose's
//! parts no script moved), a sub-mesh whose matrix index is past its mesh's palette, a node with a
//! mesh of its own that is no SEAL's clone.

use super::*;

/// A node kept for later (`tag_DelayedNode`).
pub(super) struct Delayed<'a> {
    pub m: M44,
    /// `m_atom`: the world child being drawn (the SEAL).
    pub atom: usize,
    pub node: &'a Node,
    /// The box a node that borrows its parent's reads (`NodeBBox`).
    pub parent_box: [f32; 6],
    pub fov: u32,
    pub opacity: f32,
    pub add_color: [f32; 3],
    pub light_scale: f32,
    pub fog: bool,
}

/// `m_transparent` (bit 7 of the flags word).
const F_TRANSPARENT: u32 = 1 << 7;

/// `GetSubMesh`: the first visual's matrix index when it is a sub-mesh (type 2).
fn sub_mesh(n: &Node) -> Option<u32> {
    let v = n.visuals.first()?.borrow();
    (v.ty == 2).then(|| v.matrix_id.unwrap_or(0xABCD))
}

impl<'a> Frame<'a> {
    /// A cloned mesh's level `lod`: its source archive, the head's position, and the copy's
    /// quadwords after the head as `CMesh::Clone`/`AddLOD`'s `SetMeshBuffer` made them -- each matrix
    /// select (9) a reference to the clone's palette matrix, each data select (7, 10-12) at the
    /// archive's block, the resolved texture selects as the archive holds them.
    pub(super) fn clone_chain(&self, child: usize, lod: usize) -> R<(&'a Mdl, usize, Vec<Q>)> {
        let c = self.world.clones.get(&child).ok_or("a mesh with no clone")?;
        let &(mid, head, block) = c.src.get(lod).ok_or("a level of detail past the clone's")?;
        let mdl = self.mdl(mid)?;
        let n = mdl.data.get(head..head + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or("a head past its archive")? as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let p = head + 16 * (i + 1);
            let mut w = mdl_q(self.world, self.assets, mdl, p).ok_or("a select past its archive")?;
            if !mdl.textured.contains_key(&p) {
                let kind = mdl.data[p + 2];
                let word = u32::from_le_bytes(mdl.data[p + 4..p + 8].try_into().unwrap());
                match kind {
                    9 => {
                        if word >= c.palette {
                            return Err("a matrix select past the palette".into());
                        }
                        w[1] = Word::P(Ptr::Palette {
                            seal: child as u16,
                            idx: word as u16,
                        });
                    }
                    7 | 10 | 11 | 12 => {
                        w[1] = Word::P(Ptr::Mdl {
                            mdl: mid as u16,
                            pos: (block as u32).wrapping_add(word),
                        });
                    }
                    _ => {}
                }
            }
            out.push(w);
        }
        Ok((mdl, head, out))
    }

    pub(super) fn node_bbox_pub(n: &Node, parent: Option<[f32; 6]>) -> R<[f32; 6]> {
        Self::node_bbox(n, parent)
    }

    /// `NodeBBox(node)`: its own box, or its parent's when it borrows it.
    fn node_bbox(n: &Node, parent: Option<[f32; 6]>) -> R<[f32; 6]> {
        if n.flags() & F_PARENT_BBOX != 0 {
            parent.ok_or_else(|| "a node using its parent's box at the top".to_string())
        } else {
            Ok(n.bbox())
        }
    }

    /// `CTextureAssetCharacterList::TestFOV(cam, &common)`: each set's active nodes' boxes carried
    /// by their own matrices tested against the view (no clip word kept; the clip register still
    /// takes them), each node's in-view bit set from it; the first set in view that is not the
    /// common phase's, and the common one apart.
    pub(super) fn sets_test_fov(&mut self, visible: &mut Vec<u32>) -> R<(Option<usize>, Option<usize>)> {
        let (mut found, mut common) = (None, None);
        visible.clear();
        for (k, set) in self.world.char_sets.iter().enumerate() {
            let mut n = 0;
            for &c in &set.nodes {
                let node = &self.world.tree.children[c];
                if node.flags() & F_ACTIVE == 0 {
                    continue;
                }
                if node.unknown {
                    return Err("a character set's node on the creation pose (not known here)".into());
                }
                let b = Self::node_bbox(node, Some(self.world.tree.bbox()))?;
                let m = node.matrix();
                let cs = corners(&b).map(|p| vu0::transform4(&m, &p));
                let (v, _) = self.cam.test_fov(&mut self.clip, &cs);
                let mut seen = v != 2;
                // the record's count for the set where it settles every node: none, or all the
                // active ones (`set_visible`: the port's TestFOV, tick-side state here)
                if let Some(&want) = self.set_visible.as_ref().and_then(|w| w.get(k)) {
                    let active = set.nodes.iter().filter(|&&c| self.world.tree.children[c].flags() & F_ACTIVE != 0).count() as i32;
                    if want == 0 {
                        seen = false;
                    } else if want == active {
                        seen = true;
                    }
                }
                if std::env::var_os("MSTART_SETS").is_some() {
                    eprintln!(
                        "[sets] set {k} node {} box {:?} at {:?} verdict {v}",
                        String::from_utf8_lossy(&node.name),
                        b,
                        &m[12..15]
                    );
                }
                self.in_view.insert(c, seen);
                n += seen as u32;
            }
            visible.push(n);
            if n != 0 {
                if set.phase == 2 {
                    if common.is_none() {
                        common = Some(k);
                    }
                } else if found.is_none() {
                    found = Some(k);
                }
            }
        }
        Ok((found, common))
    }

    /// `CPipe::RenderMesh(node, mesh, matrix, fov)`: `child` the world child (the SEAL) whose
    /// clone is drawn, `own` whether this node holds the mesh.
    pub(super) fn render_mesh(&mut self, child: usize, node: &'a Node, parent_box: Option<[f32; 6]>, mut matrix: M44, mut fov: u32) -> R<()> {
        self.tr(4, Some(&node.name));
        let f = node.flags();
        if f & F_ACTIVE == 0 {
            return Ok(());
        }
        if node.unknown {
            return Err("RenderMesh: a bone on the creation pose (not known here)".into());
        }
        let own = node.is_mesh();
        if own {
            if !self.world.clones.contains_key(&child) || self.atom_child != Some(child) {
                return Err("a node with a mesh of its own that is no SEAL's clone".into());
            }
            if !self.cam.can_see_region(1 << (f >> 13 & 0x1F)) {
                return Ok(());
            }
        }
        let m = vu0::mul(&self.top(), &node.matrix());
        self.stack.push(m);
        let bbox = Self::node_bbox(node, parent_box)?;
        if own {
            if fov != 1 {
                let c = corners(&bbox).map(|p| vu0::transform4(&m, &p));
                let (v, cw) = self.cam.test_fov(&mut self.clip, &c);
                self.st.clip_word = cw;
                fov = v as u32;
                if fov == 2 {
                    if f & F_BUMPMAP != 0 {
                        self.in_view.insert(child, false);
                    }
                    self.stack.pop();
                    return Ok(());
                }
            }
            if f & F_BUMPMAP != 0 && !self.draw_chars {
                self.in_view.insert(child, true);
                self.stack.pop();
                return Ok(());
            }
            self.stack.push(vu0::IDENTITY);
            self.st.add_color = [0.0; 3];
            matrix = m;
        }
        // PushNodeOpacity: m_Opacity is 1 on every node a SEAL is made of
        let sub = sub_mesh(node);
        if !own && sub.is_none() {
            self.save_delayed(&matrix, node, parent_box, fov)?;
        }
        if let Some(idx) = sub {
            let c = self.world.clones.get(&child).ok_or("a sub-mesh with no clone")?;
            if idx >= c.palette {
                return Err("a sub-mesh's matrix index past its mesh's palette".into());
            }
            self.palettes.insert((child, idx), Some(m));
        }
        for c in &node.children {
            if sub_mesh(c).is_some() || c.is_mesh() {
                self.render_mesh(child, c, Some(bbox), matrix, fov)?;
            } else {
                self.save_delayed(&matrix, c, Some(bbox), fov)?;
            }
        }
        if own {
            self.stack.pop();
            // SetLOD(0, the scaled range): the first level reaching past it
            let d = self.cam.scaled_range_sq(&[m[12], m[13], m[14]]);
            let c = &self.world.clones[&child];
            if c.lods.len() > 1
                && let Some(k) = c.lods.iter().position(|l| d < l.0)
            {
                self.lods.insert(child, k);
            }
            self.mesh_child = Some(child);
            self.cur_bbox = bbox;
            let r = self.visuals_world(node, fov);
            self.mesh_child = None;
            r?;
        }
        self.stack.pop();
        Ok(())
    }

    /// `RenderVisual(node, fov)` under RenderWorld (the atom the pipe's `m_node`).
    fn visuals_world(&mut self, node: &'a Node, fov: u32) -> R<()> {
        let atom = &self.world.tree.children[self.atom_child.ok_or("RenderVisual with no atom")?];
        self.visuals(atom, node, fov)
    }

    /// `CPipe::SaveDelayedNode(matrix, node, fov)`.
    fn save_delayed(&mut self, matrix: &M44, node: &'a Node, parent_box: Option<[f32; 6]>, fov: u32) -> R<()> {
        let f = node.flags();
        if f & F_ACTIVE == 0 || f & F_HAS_VISUALS == 0 {
            return Ok(());
        }
        let opacity = *self.opacity.last().unwrap();
        self.delayed.push(Delayed {
            m: vu0::mul(matrix, &self.top()),
            atom: self.atom_child.ok_or("a delayed node with no atom")?,
            node,
            parent_box: parent_box.unwrap_or([0.0; 6]),
            fov,
            opacity,
            add_color: self.st.add_color,
            light_scale: self.st.global_light_scale,
            fog: self.do_fog,
        });
        if opacity < 0.992_187_5 || f & F_TRANSPARENT != 0 {
            // AddAlphaTextures: its visuals' lists, then each active child's with visuals
            self.add_alpha_textures(node);
            for c in &node.children {
                if c.flags() & F_ACTIVE != 0 && c.flags() & F_HAS_VISUALS != 0 {
                    self.add_alpha_textures(c);
                }
            }
        }
        Ok(())
    }

    /// `CPipe::AddAlphaTextures(node)`: each visual's `m_dynTexList` to the alpha pass's list.
    fn add_alpha_textures(&mut self, n: &Node) {
        for v in &n.visuals {
            let v = v.borrow();
            let mut t = v.textures.clone();
            t.extend(v.detail_tex.iter().flatten().copied());
            self.alpha_extra.push((self.alpha.len(), t));
        }
    }

    /// `CPipe::RenderDelayedNodes()`.
    pub(super) fn render_delayed(&mut self) -> R<()> {
        self.landmark_enable(false);
        self.tr(9, None);
        let list = std::mem::take(&mut self.delayed);
        let mut cur: Option<usize> = None;
        for d in &list {
            let atom = &self.world.tree.children[d.atom];
            // the light lists rebuilt when the atom changes (m_node starts 0)
            if cur != Some(d.atom) {
                cur = Some(d.atom);
                self.build_light_map_list(atom, Some(d.atom))?;
            }
            self.atom_child = Some(d.atom);
            self.stack.push(d.m);
            self.opacity.push(d.opacity);
            self.st.add_color = d.add_color;
            self.do_fog = d.fog;
            // m_socom2_a1 & 4 (a character): its own scale byte, the constructor's -1
            self.st.global_light_scale = if atom.character { 1.0 } else { d.light_scale };
            self.atom_flags = atom.flags();
            self.atom_opacity = 1.0;
            let alt = self.cam.alt_fog();
            if alt {
                // the node drawn with the camera's altitude fog as the SEAL's first visual's bit 19
                let b19 = atom.visuals.first().is_some_and(|v| v.borrow().flags & (1 << 19) != 0);
                self.cam.set_alt_fog(b19);
            }
            let r = self.node(atom, d.node, Some(d.parent_box), d.fov, 0);
            self.cam.set_alt_fog(alt);
            r?;
            self.st.global_light_scale = 1.0;
            self.opacity.pop();
            self.stack.pop();
        }
        Ok(())
    }
}
