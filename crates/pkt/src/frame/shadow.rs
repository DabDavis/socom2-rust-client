//! The player's shadow in RenderWorld's frame (zrender/zrndr_pipe.cpp, znode/node_shadow.cpp,
//! znode/vis_vu.cpp): the shadow pass ahead of the grid's walk -- each render map's `Update` (the
//! SEAL's posed tree's box, the view from the light along the world's shadow vector, the light
//! placed and ranged, the packet that points the GS at the shadow texture and clears it) and the
//! SEAL drawn into it (`RenderMeshShadow` / `RenderNodeShadow`: every visual under the static
//! 0x4B4A60, VuUpdate's one-packet branch), `zVid_FrameRestore`, the camera's block again -- then
//! the light lists (`BuildLightMapList`: the shadow listed for a node of the three nearest rings it
//! reaches, unless the node is the SEAL itself) and the shadow-map pass of a visual that takes it
//! (`VuShadowMap`).
//!
//! **Refused**: more than one render map (the second shares the first's texture: its `Update` keeps
//! the last frame's view, which this side does not carry), a bone on the creation pose.

use super::*;
use gamez::node::{F_ACTIVE, F_DYNAMIC_LIGHT, F_DYNAMIC_MOTION, F_HAS_MESH, F_HAS_VISUALS};

/// OVL1 `data_003DFD40`: the render map's 208-byte GS packet's template (26 doublewords).
pub const RENDER_MAP_TEMPLATE: u32 = 0x003D_FD40;
/// OVL1 `framecode` (zVid_FrameRestore's `ref`: its first 8 quadwords).
pub const FRAMECODE: u32 = 0x003E_0980;

/// A render map as this frame's `Update` leaves it (the constructor's part is the world's
/// [`gamez::world::RenderMap`]).
#[derive(Clone, Debug, Default)]
pub struct MapFrame {
    /// `m_mtx0` (the view from the light), `m_mtx1` (to the texture's pixels), `m_mtx2` (to its UVs).
    pub mtx0: M44,
    pub mtx1: M44,
    pub mtx2: M44,
    /// The light: `m_matrix[3]` (SetPos), `m_maxRange` and `m_invDeltaRange` (SetMaxRange),
    /// `m_dir` (the shadow vector, w 0), `m_worldToUV`.
    pub pos: [f32; 3],
    pub max_range: f32,
    pub inv_delta_range: f32,
    pub dir: [f32; 4],
    pub w2uv: M44,
}

/// `sceVu0OuterProduct` (the port's libvu0).
fn outer(v1: &[f32; 4], v2: &[f32; 4]) -> [f32; 4] {
    let x = v1[1] * v2[2] - v2[1] * v1[2];
    let y = v1[2] * v2[0] - v2[2] * v1[0];
    let z = v1[0] * v2[1] - v2[0] * v1[1];
    [x, y, z, 0.0]
}

/// `sceVu0CameraMatrix(m, p, zd, yd)` (the port's libvu0).
pub fn camera_matrix(p: &[f32; 4], zd: &[f32; 4], yd: &[f32; 4]) -> M44 {
    let mut m0 = vu0::unit();
    let xd = outer(yd, zd);
    let r0 = vu0::normalize(&xd);
    let r2 = vu0::normalize(zd);
    let r1 = outer(&r2, &r0);
    m0[0..4].copy_from_slice(&r0);
    m0[4..8].copy_from_slice(&r1);
    m0[8..12].copy_from_slice(&r2);
    m0[12] += p[0];
    m0[13] += p[1];
    m0[14] += p[2];
    vu0::invers(&m0)
}

/// `BoxCorners4` / `GetBBoxCorners`' order, w 1.
fn corners4(b: &[f32; 6]) -> [[f32; 4]; 8] {
    let (n, x) = (&b[0..3], &b[3..6]);
    [
        [n[0], n[1], x[2], 1.0],
        [n[0], n[1], n[2], 1.0],
        [x[0], n[1], n[2], 1.0],
        [x[0], n[1], x[2], 1.0],
        [n[0], x[1], x[2], 1.0],
        [n[0], x[1], n[2], 1.0],
        [x[0], x[1], n[2], 1.0],
        [x[0], x[1], x[2], 1.0],
    ]
}

/// A point taken into a box (`AddPoint` / func_005B6490's min and max, `<=` and `>=`).
fn add_point(b: &mut [f32; 6], p: &[f32]) {
    for k in 0..3 {
        b[k] = if p[k] <= b[k] { p[k] } else { b[k] };
        b[3 + k] = if p[k] >= b[3 + k] { p[k] } else { b[3 + k] };
    }
}

/// `func_005B6490(node, box)`: an active node with visuals grown into the box -- its matrix onto
/// the stack, its active children with visuals first, then its own box's corners.
fn tree_box(node: &Node, top: &M44, b: &mut [f32; 6]) -> Result<(), String> {
    let f = node.flags();
    if f & F_ACTIVE == 0 || f & F_HAS_VISUALS == 0 {
        return Ok(());
    }
    if node.unknown {
        return Err("the shadow's box: a bone on the creation pose (not known here)".into());
    }
    let m = vu0::mul(top, &node.matrix());
    for c in &node.children {
        let cf = c.flags();
        if cf & F_HAS_VISUALS != 0 && cf & F_ACTIVE != 0 {
            tree_box(c, &m, b)?;
        }
    }
    if !node.visuals.is_empty() {
        let nb = node.bbox();
        let (n, x) = (&nb[0..3], &nb[3..6]);
        let cs = [
            [n[0], n[1], x[2]],
            [n[0], n[1], n[2]],
            [x[0], n[1], n[2]],
            [x[0], n[1], x[2]],
            [n[0], x[1], x[2]],
            [n[0], x[1], n[2]],
            [x[0], x[1], n[2]],
            [x[0], x[1], x[2]],
        ];
        for c in &cs {
            add_point(b, &vu0::transform3(&m, c));
        }
    }
    Ok(())
}

impl<'a> Frame<'a> {
    /// RenderWorld's `if (world->m_shadows.size())` block.
    pub(super) fn shadow_pass(&mut self) -> R<()> {
        if self.world.render_maps.len() > 1 {
            return Err("a second render map (its Update keeps the last frame's view)".into());
        }
        self.apply_shadow = false;
        self.st.shadow_pass = true;
        self.st.lighting = false;
        self.st.fog_enable = false;
        self.ztest_set(false); // AlphaEnable(true)
        self.maps.clear();
        let mut last: Option<u32> = None;
        for k in 0..self.world.render_maps.len() {
            let child = self.world.render_maps[k].child;
            // the map's texture: m_shadowTex[k], all one texture
            let tex = gamez::world::SHADOW_TEX;
            self.atom_child = Some(child);
            self.map_update(k, last != Some(tex))?;
            last = Some(tex);
            let node = &self.world.tree.children[child];
            if node.flags() & F_HAS_MESH != 0 {
                self.render_mesh_shadow(child, node, None)?;
            } else {
                self.render_node_shadow(child, node)?;
            }
        }
        self.st.shadow_pass = false;
        // zVid_FrameRestore: framecode's first 8 quadwords by reference (FLUSH, DIRECT 8)
        let p = self.spr.get_packet(false);
        self.spr.set(p, [Word::V(0x3000_0008), Word::P(Ptr::Image(FRAMECODE)), Word::V(0x1100_0000), Word::V(0x5000_0008)]);
        self.spr.fifo_kick(p, 1);
        // the camera's block again
        let block: Vec<Q> = self.cam.frame.as_chunks::<4>().0.iter().map(|c| q(*c)).collect();
        for (i, b) in block.iter().enumerate() {
            self.spr.set(crate::spr::FRAME_AT + i as u32, *b);
        }
        self.spr.fifo_kick(crate::spr::FRAME_AT, crate::camera::FRAME_QWC as u32);
        Ok(())
    }

    /// `CRenderMap::Update(newTexture)`, then its packet kicked: the DMA reference to the GS
    /// packet (FLUSH, DIRECT 13), the view through the pixel matrix unpacked to VU1 4..7, the
    /// render's GIF tag to 0x1A.
    fn map_update(&mut self, k: usize, new_texture: bool) -> R<()> {
        let rm = &self.world.render_maps[k];
        let node = &self.world.tree.children[rm.child];
        if !new_texture {
            return Err("a render map sharing the last one's texture (Update keeps its old view)".into());
        }
        // the tree's box about the node (func_005B67F0 from a zero box; the unit matrix pushed)
        let mut b = [0f32; 6];
        let first = node.children.first().ok_or("a render map's node with no child")?;
        tree_box(first, &vu0::IDENTITY, &mut b)?;
        let nm = node.matrix();
        let mut center = [0f32; 3];
        for i in 0..3 {
            let half = (b[3 + i] - b[i]) * 0.5;
            center[i] = b[i] + half + nm[12 + i];
        }
        let size = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
        let sy = size[1];
        let mut big = if size[0] > sy { size[0] } else { sy };
        let sz = size[2];
        big = if sz > big { sz } else { big };
        let max_range = 1.5 * big;
        let inv_delta_range = 1.0 / (max_range - rm.min_range);
        let v = self.world.shadow_vector;
        let dir = [v[0], v[1], v[2], 0.0];
        let pos = [center[0], center[1], center[2], 0.0];
        let mtx0 = camera_matrix(&pos, &dir, &rm.axis);
        let m = vu0::mul(&mtx0, &nm);
        let cs = corners4(&b).map(|c| vu0::transform4(&m, &c));
        // the corners through the view on the scratchpad (its first eight quadwords)
        for (i, c) in cs.iter().enumerate() {
            self.spr.set(i as u32, qf(*c));
        }
        let mut eb = [0f32; 6];
        for c in &cs {
            add_point(&mut eb, c);
        }
        let ext = [eb[3] - eb[0], eb[4] - eb[1], eb[5] - eb[2]];
        // data_0045C348 (one scale per axis) is 0 in the image: the largest extent
        let mut e = if ext[0] > ext[1] { ext[0] } else { ext[1] };
        e = if ext[2] > e { ext[2] } else { e };
        let sx = 1.0 / e;
        let mut mtx1 = vu0::unit();
        mtx1[12] = 2048.0;
        mtx1[13] = 2048.0;
        let mut mtx2 = vu0::unit();
        mtx2[12] = 0.5;
        mtx2[13] = 0.5;
        mtx1[0] = rm.size * sx;
        mtx1[5] = rm.size * sx;
        mtx2[0] = rm.bias * sx;
        mtx2[5] = rm.bias * sx;
        let w2uv = vu0::mul(&mtx2, &mtx0);
        let pix = vu0::mul(&mtx1, &mtx0);
        let mf = MapFrame {
            mtx0,
            mtx1,
            mtx2,
            pos: center,
            max_range,
            inv_delta_range,
            dir,
            w2uv,
        };
        if self.maps.len() <= k {
            self.maps.resize(k + 1, MapFrame::default());
        }
        self.maps[k] = mf;
        // the packet: m_dmaRef, m_vif0, the matrix, m_vif1, m_giftag (0x3025C00000008000, 0x412)
        let p = self.spr.get_packet(false);
        self.spr.set(
            p,
            [
                Word::V(0x3000_000D),
                Word::P(Ptr::RenderMap { map: k as u16, prim: if new_texture { 6 } else { 0 } }),
                Word::V(0x1100_0000),
                Word::V(0x5000_000D),
            ],
        );
        self.spr.set(p + 1, q([0x1000_0004, 0, 0x0100_0101, 0x6C04_0004]));
        for i in 0..4u32 {
            let r = 4 * i as usize;
            self.spr.set(p + 2 + i, qf([pix[r], pix[r + 1], pix[r + 2], pix[r + 3]]));
        }
        self.spr.set(p + 6, q([0x1000_0001, 0, 0x0100_0101, 0x6C01_001A]));
        self.spr.set(p + 7, q([0x0000_8000, 0x3025_C000, 0x412, 0]));
        self.spr.fifo_kick(p, 8);
        Ok(())
    }

    /// `CPipe::RenderNodeShadow(node)`.
    fn render_node_shadow(&mut self, child: usize, node: &'a Node) -> R<()> {
        let f = node.flags();
        if f & F_ACTIVE == 0 || f & F_HAS_VISUALS == 0 {
            return Ok(());
        }
        if node.unknown {
            return Err("RenderNodeShadow: a node on the creation pose (not known here)".into());
        }
        let nm = node.matrix();
        let identity = is_identity(&nm);
        let m = if identity {
            self.top()
        } else {
            let m = vu0::mul(&self.top(), &nm);
            self.stack.push(m);
            m
        };
        if !node.visuals.is_empty() {
            let atom = &self.world.tree.children[child];
            self.node_setup(atom.flags(), atom.shade, node, &m);
            self.lights_packet(node, 1, 1.0)?;
            for vr in &node.visuals {
                let v = vr.borrow();
                let h = head_of(&v);
                if h.lod != 0 {
                    let lod = self.world.lod.as_ref().ok_or("an LOD table the read overran")?;
                    if let Some(band) = lod.get(h.lod as usize - 1) {
                        let d = self.cam.scaled_range_sq(&[m[12], m[13], m[14]]);
                        let mut fade = 0.0;
                        if !draw_lod(band, d, &mut fade) {
                            continue;
                        }
                    }
                }
                self.tr(6, None);
                self.tr(7, None);
                self.vu_update(&v)?;
            }
        }
        for c in &node.children {
            self.render_node_shadow(child, c)?;
        }
        if !identity {
            self.stack.pop();
        }
        Ok(())
    }

    /// `CPipe::RenderMeshShadow(node, mesh, matrix)`: `matrix` None until a node with a mesh of
    /// its own takes it over.
    fn render_mesh_shadow(&mut self, child: usize, node: &'a Node, mut matrix: Option<M44>) -> R<()> {
        if node.unknown {
            return Err("RenderMeshShadow: a bone on the creation pose (not known here)".into());
        }
        let own = node.is_mesh();
        let sub = node.visuals.first().and_then(|v| {
            let v = v.borrow();
            (v.ty == 2).then(|| v.matrix_id.unwrap_or(0xABCD))
        });
        let m = vu0::mul(&self.top(), &node.matrix());
        self.stack.push(m);
        if own {
            if !self.world.clones.contains_key(&child) {
                return Err("a node with a mesh of its own that is no SEAL's clone".into());
            }
            self.stack.push(vu0::IDENTITY);
            matrix = Some(m);
        }
        if let Some(idx) = sub {
            let c = self.world.clones.get(&child).ok_or("a sub-mesh with no clone")?;
            if idx >= c.palette {
                return Err("a sub-mesh's matrix index past its mesh's palette".into());
            }
            self.palettes.insert((child, idx), Some(m));
        }
        for c in &node.children {
            let csub = c.visuals.first().is_some_and(|v| v.borrow().ty == 2);
            if csub {
                self.render_mesh_shadow(child, c, matrix)?;
            } else {
                let mm = matrix.ok_or("a plain node under a mesh with none")?;
                let t = vu0::mul(&mm, &self.top());
                self.stack.push(t);
                let r = self.render_node_shadow(child, c);
                self.stack.pop();
                r?;
            }
        }
        if own {
            let atom = &self.world.tree.children[child];
            self.node_setup(atom.flags(), atom.shade, node, &m);
            self.lights_packet(node, 1, 1.0)?;
            // SetLOD(0u, 1u): the second level, clamped to the last
            let n = self.world.clones[&child].lods.len();
            self.lods.insert(child, 1.min(n.saturating_sub(1)));
            self.mesh_child = Some(child);
            for vr in &node.visuals {
                let v = vr.borrow();
                self.tr(6, None);
                self.tr(7, None);
                let r = self.vu_update(&v);
                if r.is_err() {
                    self.mesh_child = None;
                }
                r?;
            }
            self.mesh_child = None;
            self.stack.pop();
        }
        self.stack.pop();
        Ok(())
    }

    /// `CPipe::BuildLightMapList(node)` with the world's light maps its render maps: the shadow
    /// listed when shadows apply, the node is not the map's own instance, and it reaches the
    /// node's bounding sphere on the lit side. The light list proper stays empty.
    pub(super) fn build_light_map_list(&mut self, node: &Node, child: Option<usize>) -> R<()> {
        self.shadow_list.clear();
        if self.world.render_maps.is_empty() {
            return Ok(());
        }
        let b = Self::node_bbox_pub(node, Some(self.world.tree.bbox()))?;
        let half = [(b[3] - b[0]) * 0.5, (b[4] - b[1]) * 0.5, (b[5] - b[2]) * 0.5];
        let r = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        let c = [b[0] + half[0], b[1] + half[1], b[2] + half[2]];
        let center = vu0::transform3(&node.matrix(), &c);
        let is_model = node_type(node) == 2;
        let mut n = 0;
        for k in 0..self.world.render_maps.len() {
            if n >= 6 {
                break;
            }
            // (m_active: a light map is made active)
            if self.apply_shadow {
                let inst = self.world.render_maps[k].child;
                if !is_model || child != Some(inst) {
                    let mf = self.maps.get(k).ok_or("a light map no shadow pass placed")?;
                    let d = [center[0] - mf.pos[0], center[1] - mf.pos[1], center[2] - mf.pos[2]];
                    let rr = r + mf.max_range;
                    let v = self.world.shadow_vector;
                    let side = d[0] * v[0] + d[2] * v[2] < -r;
                    if !side && d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < rr * rr {
                        if !self.shadow_list.contains(&k) {
                            self.shadow_list.push(k);
                        }
                        n += 1;
                    }
                }
            }
        }
        Ok(())
    }

    /// RenderWorld's per-atom switch for the three nearest rings: `m_applyShadow = !lit`, lit a
    /// dynamic node (moving and lit) that casts a shadow itself (`m_socom2_a1` bit 5,
    /// PostCreateSeal's for the player).
    pub(super) fn set_apply_shadow_for(&mut self, a: usize) {
        let n = &self.world.tree.children[a];
        let f = n.flags();
        let dynamic = f & F_DYNAMIC_MOTION != 0 && f & F_DYNAMIC_LIGHT != 0;
        let casts = self.world.render_maps.iter().any(|m| m.child == a);
        self.apply_shadow = !(dynamic && casts);
    }

    /// `VuShadowMap(&p, tag)`: per map a command, the shadow texture's select, the light's place
    /// and direction in model space, its projection into model space, its range and falloff, its
    /// colour and opacity -- the first out of room ends the passes.
    pub(super) fn shadow_map(&mut self, cursor: &mut u32, tag: u32) -> R<bool> {
        let mut qp = *cursor;
        for &k in &self.shadow_list.clone() {
            if qp + 15 >= self.st.room_end {
                return Ok(false);
            }
            let p = *cursor;
            qp = p + 1;
            let ctx = self.st.ctx;
            self.command(p, tag, ctx, 1);
            self.copy_select(qp, gamez::world::SHADOW_TEX)?;
            let mf = self.maps.get(k).ok_or("a shadow map no shadow pass placed")?.clone();
            let rm = &self.world.render_maps[k];
            let (opacity, diffuse) = (rm.opacity, rm.diffuse);
            let pos = vu0::transform4(&self.st.w2m, &[mf.pos[0], mf.pos[1], mf.pos[2], 1.0]);
            self.spr.set(qp + 10, qf(pos));
            let dir = vu0::transform4(&self.st.w2m, &mf.dir);
            self.spr.set(qp + 11, qf(dir));
            let m = vu0::mul(&mf.w2uv, &self.st.m2w);
            for i in 0..4u32 {
                let r = 4 * i as usize;
                self.spr.set(qp + 6 + i, qf([m[r], m[r + 1], m[r + 2], m[r + 3]]));
            }
            self.spr.set_word(qp + 12, 2, Word::V(mf.max_range.to_bits()));
            self.spr.set_word(qp + 12, 3, Word::V(mf.inv_delta_range.to_bits()));
            self.spr.set(qp + 13, qf([diffuse[0], diffuse[1], diffuse[2], opacity]));
            qp += 14;
            *cursor = qp;
            self.shadow_maps += 1;
        }
        Ok(true)
    }
}

/// `m_type` (the params' halfword at 0x58).
fn node_type(n: &Node) -> u16 {
    u16::from_le_bytes([n.params[0x58], n.params[0x59]])
}
