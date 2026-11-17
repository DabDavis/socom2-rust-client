//! `CPipe::RenderWorld` whole (zrender/zrndr_pipe.cpp:695), as oracle op 17 runs it: the prelude
//! (the fog colour as FOGCOL, the camera's block, AlphaEnable, the world buffer's signal), the
//! grid's ordered walk from the camera (`SetTraversalBoundaryOrdered` over the frustum's hull,
//! `buildOrderedCellAtomList`, `GetNextAtomOrdered`) -- its cells (`RenderCell`: the cell's fog,
//! its clutter lists, `CClutter::Render`) and its entities (`RenderAtom` / `PrepareAtom` /
//! `RenderNode`), the three nearest rings first, then the rest past the mid plane's test, the cells
//! drawn again -- the landmarks, the texture commands (the common, alpha and HUD buffers' loads, the
//! alpha buffer's signal) and the alpha pass in `CAlpha::Insert`'s depth order.
//!
//! The characters (`chars.rs`): the grid's walk marks a bump-mapped node in view and goes on
//! (`m_drawCharacters` off); the sets are tested (`TestFOV`), the first one's buffer loaded after
//! the three nearest rings; after the landmarks each set in view draws in its own buffer while the
//! next one's loads, the common buffer last, then the delayed nodes (the gear and the eyes) under
//! the common buffer's signal.
//!
//! **Refused** (the frame ends there, [`WorldFrame::refused`]): what RenderWorld does that this
//! side has not written -- a shadow map (a player's SEAL: the shadow pass, its light map), a cell
//! with visuals of its own, a prop in the rotation form (`ClutterTick` / `GetMatrix`'s quaternions),
//! a clutter mesh or a mesh child of a plain node, the ordered walk overrunning its 1600 entries (the
//! game writes past the array), and `chars.rs`'s.
//!
//! **Not modelled, because the world has none** (op 17 counts them): light maps (the light and
//! shadow lists stay empty), the projected maps (the one caster on the disc, M61's, is listed only
//! for a node with `m_socom2_a1` bit 6, which no load sets), particles (`Particle::Render` and the
//! alpha pass's ranges draw nothing).

use super::*;
use std::collections::{HashMap, HashSet};

/// A texture command RenderWorld queues, by render phase and slot (`TexPhase[phase][slot]`), with
/// the kick its FIFO packet is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexCmd {
    Load(usize, usize),
    Signal(usize, usize),
    /// A character set's own buffer (the texture manager's index) set up, then loaded: `Setup(0,
    /// TexBufParams[0])` (0), `Setup(TexBufParams[0], TexBufParams[1])` (1), `Setup(TexBufParams[1],
    /// 1)` (2).
    LoadSet(usize, u8),
    SignalSet(usize),
}

/// A buffer the character pass names (`m_assetCharacter[i]`): a set's own or a phase's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharBuf {
    Own(usize),
    Phase(usize, usize),
}

/// RenderWorld's frame.
#[derive(Clone, Debug, Default)]
pub struct WorldFrame {
    /// Every kick, in order.
    pub kicks: Vec<Vec<Q>>,
    /// Op 17's trace: (kind, the kick it starts at, the node's name).
    pub trace: Vec<(u8, usize, Option<Vec<u8>>)>,
    /// The texture commands and the kick each one's packet is.
    pub cmds: Vec<(TexCmd, usize)>,
    /// The alpha pass's per-frame texture list (`m_alpha.m_dyntexlist`, which RenderWorld hands
    /// the alpha buffer), visual by visual in the order RenderVisual added them: see [`AlphaTex`].
    pub alpha_textures: Vec<AlphaTex>,
    pub cells_drawn: u32,
    pub clutter_drawn: u32,
    pub refused: Option<String>,
    /// RenderWorld's answer (the buffer set in use) and `m_delayedNodeNum`.
    pub result: i32,
    pub delayed: u32,
    /// The state the frame leaves for the next: each SEAL's in-view bit, each clone's palette and
    /// level of detail ([`Frame::in_view`], [`Frame::palettes`], [`Frame::lods`]).
    pub in_view: HashMap<usize, bool>,
    pub palettes: crate::vif::Palettes,
    pub lods: HashMap<usize, usize>,
    /// The clip word (`data_004B4E58`) as the frame left it: the next frame's shadow pass reads it
    /// before any FOV test (VuObjectSetup), so a frame hands it on as it does the in-view bits.
    pub clip_word: u32,
    /// The nodes the walk counted a visual of ([`Frame::rendered`]).
    pub rendered: Vec<Vec<u8>>,
}

/// A translucent visual's part of the alpha pass's list: its `m_dynTexList`'s handles -- its views'
/// textures, then its detail layers' (texture ids `lib << 16 | index`) -- whether
/// `GenerateLightList`'s search reached it (a transparent visual of the world's tree: the search
/// appended its textures' mip levels, `AddMipLevels(.., 19)`, which the texture manager knows), and
/// its material's texture (`Add(tex, true)` after the list).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlphaTex {
    pub textures: Vec<u32>,
    pub searched: bool,
    pub material: Option<u32>,
}

/// One walk entry: a cell (its index) or a world child.
#[derive(Clone, Copy, Debug)]
enum Atom {
    Cell(usize),
    Node(usize),
}

/// `CCamera::theta_x_z`.
fn theta_x_z(p1: &[f32; 3], p2: &[f32; 3]) -> (f32, f32) {
    let dx = p2[0] - p1[0];
    let dz = p1[2] - p2[2];
    let mut t = dx.abs() + dz.abs();
    let dist = t;
    if t != 0.0 {
        t = dz / t;
    }
    if dx < 0.0 {
        t = 2.0 - t;
    } else if dz < 0.0 {
        t += 4.0;
    }
    (t, dist)
}

/// `CCamera::find_convex_hull_xz`: the hull's count (0 when the walk never closes); the points
/// reordered in place (one slot past `n` used).
fn convex_hull_xz(p: &mut [[f32; 3]; 6], n: usize) -> usize {
    let mut max = 0;
    for i in 1..n {
        if p[i][2] > p[max][2] || (p[i][2] == p[max][2] && p[i][0] < p[max][0]) {
            max = i;
        }
    }
    p[n] = p[max];
    let mut best = 0.0f32;
    for m in 0..n {
        p.swap(m, max);
        let min = best;
        best = 4.0;
        let mut bestd = 0.0f32;
        max = n;
        for i in m + 1..=n {
            let (th, d) = theta_x_z(&p[m], &p[i]);
            if th < min || d <= 0.0 {
                continue;
            }
            if th < best || (th == best && d > bestd) {
                max = i;
                best = th;
                bestd = d;
            }
        }
        if max == n {
            return m + 1;
        }
    }
    0
}

/// The ordered walk's state (CGrid's members it uses).
struct Walk {
    pnts: Vec<[f32; 3]>,
    edge: Vec<[f32; 3]>,
    ix: i32,
    ixb: i32,
    iz: i32,
    izb: i32,
    view: (i32, i32),
    /// m_orderedCells.m_Atoms: (cell, ring, x, z); the entries past the count as the last walk
    /// left them (op 17 makes every ring -1 first).
    list: Vec<(usize, i32, i32, i32)>,
    count: usize,
    ticked: HashSet<usize>,
}

const ORDERED_MAX: usize = 1600;

impl<'a> Frame<'a> {
    /// `GridCellIndex`.
    fn gci(v: f32, o: f32, inv: f32, n: i32) -> i32 {
        ((inv * (0.0001 + (v - o))) as i32).max(0).min(n - 1)
    }

    /// `SetTraversalBoundaryOrdered(view, pnts, n, false)` and `buildOrderedCellAtomList(view)`:
    /// the cells in ring order.
    fn ordered_cells(&self, view: &[f32; 3], pnts: &[[f32; 3]], n: usize) -> R<Vec<(i32, usize)>> {
        let g = &self.world.cells;
        let n = n.min(5);
        let mut w = Walk {
            pnts: pnts[..n].to_vec(),
            edge: vec![[0.0; 3]; n],
            ix: Self::gci(pnts[0][0], g.origin[0], g.inv, g.cx),
            iz: Self::gci(pnts[0][2], g.origin[2], g.inv, g.cy),
            ixb: 0,
            izb: 0,
            view: (0, 0),
            list: vec![(0, -1, 0, 0); ORDERED_MAX],
            count: 0,
            ticked: HashSet::new(),
        };
        w.ixb = w.ix;
        w.izb = w.iz;
        for p in &pnts[..n] {
            let ix = Self::gci(p[0], g.origin[0], g.inv, g.cx);
            let iz = Self::gci(p[2], g.origin[2], g.inv, g.cy);
            w.ix = w.ix.min(ix);
            w.iz = w.iz.min(iz);
            w.ixb = w.ixb.max(ix);
            w.izb = w.izb.max(iz);
        }
        w.ixb += 1;
        w.izb += 1;
        if n == 1 {
            // gridGetGridXandZIndex: truncated on VU0, held inside the grid
            let x = ((g.inv * (pnts[0][0] - g.origin[0])) as i32).max(0).min(g.cx - 1);
            let z = ((g.inv * (pnts[0][2] - g.origin[2])) as i32).max(0).min(g.cy - 1);
            w.view = (0, 0);
            self.add_ordered(&mut w, x, z, true)?;
            return Ok(w.list[..w.count].iter().map(|e| (e.1, e.0)).collect());
        }
        for i in 0..n {
            let j = (i + 1) % n;
            let mut e = [w.pnts[j][2] - w.pnts[i][2], 0.0, w.pnts[i][0] - w.pnts[j][0]];
            let len = (e[0] * e[0] + e[2] * e[2]).sqrt();
            if len != 0.0 {
                let len = 1.0 / len;
                e[2] *= len;
                e[0] *= len;
            }
            w.edge[i] = e;
        }
        // buildOrderedCellAtomList
        let vx = ((g.inv * (0.0001 + (view[0] - g.origin[0]))) as i32).max(0).min(g.cx - 1);
        let vz = ((g.inv * (0.0001 + (view[2] - g.origin[2]))) as i32).max(0).min(g.cy - 1);
        w.view = (vx, vz);
        self.add_ordered(&mut w, vx, vz, true)?;
        let mut ring = 0;
        let mut i = 0;
        let mut more = true;
        while more && w.count < ORDERED_MAX {
            let n0 = w.count;
            while w.list[i].1 == ring {
                let (_, _, x, z) = w.list[i];
                self.add_ordered(&mut w, x - 1, z, false)?;
                self.add_ordered(&mut w, x + 1, z, false)?;
                self.add_ordered(&mut w, x, z - 1, false)?;
                self.add_ordered(&mut w, x, z + 1, false)?;
                i += 1;
                if i >= ORDERED_MAX {
                    return Err("the ordered walk read past its 1600 entries".into());
                }
            }
            i = n0;
            ring += 1;
            more = n0 != w.count;
        }
        Ok(w.list[..w.count].iter().map(|e| (e.1, e.0)).collect())
    }

    /// `gridCellOut(x, z)` for a polygon (more than two points).
    fn cell_out(&self, w: &Walk, x: i32, z: i32) -> bool {
        let g = &self.world.cells;
        let n = w.pnts.len();
        if n == 1 || n == 2 {
            return false;
        }
        let half = 0.5 * g.dim;
        let cx = half + (g.origin[0] + x as f32 * g.dim);
        let cz = half + (g.origin[2] + z as f32 * g.dim);
        for i in 0..n {
            let dx = cx - w.pnts[i][0];
            let dz = cz - w.pnts[i][2];
            let d = dx * w.edge[i][0] + dz * w.edge[i][2];
            if d < -g.cell_tol {
                return true;
            }
        }
        false
    }

    /// `addOrderedCellAtom(x, z, force)`.
    fn add_ordered(&self, w: &mut Walk, x: i32, z: i32, force: bool) -> R<()> {
        let g = &self.world.cells;
        if x >= w.ix && x < w.ixb && z >= w.iz && z < w.izb {
            let c = (x.max(0).min(g.cx - 1) + z.max(0).min(g.cy - 1) * g.cx) as usize;
            if !w.ticked.contains(&c) && (force || !self.cell_out(w, x, z)) {
                w.ticked.insert(c);
                if w.count >= ORDERED_MAX {
                    return Err("the ordered walk past its 1600 entries".into());
                }
                let ring = (x - w.view.0).abs() + (z - w.view.1).abs();
                w.list[w.count] = (c, ring, x, z);
                w.count += 1;
            }
        }
        Ok(())
    }

    /// `GetNextAtomOrdered`'s sequence: each listed cell's atoms -- the cell, then its nodes --
    /// each node once, the inactive skipped; with the ring of the cell it came from.
    fn walk_atoms(&self, cells: &[(i32, usize)]) -> Vec<(i32, Atom)> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        for &(ring, c) in cells {
            if self.world.tree.children[c].flags() & F_ACTIVE != 0 {
                out.push((ring, Atom::Cell(c)));
            }
            for &a in &self.world.cells.cells[c].atoms {
                if self.world.tree.children[a].flags() & F_ACTIVE != 0 && seen.insert(a) {
                    out.push((ring, Atom::Node(a)));
                }
            }
        }
        out
    }

    /// `zSysSprGetPacket(0)` filled and kicked (SetGSReg, FifoPacket).
    fn packet(&mut self, qs: &[[u32; 4]]) {
        let p = self.spr.get_packet(false);
        for (i, v) in qs.iter().enumerate() {
            self.spr.set(p + i as u32, q(*v));
        }
        self.spr.fifo_kick(p, qs.len() as u32);
    }

    /// `FIFO_Load` / `FIFO_Signal`: the command queued, its packet (marker 0x44444444 or
    /// 0x55555555) kicked.
    fn fifo(&mut self, c: TexCmd, cmds: &mut Vec<(TexCmd, usize)>) {
        let mark = if matches!(c, TexCmd::Load(..) | TexCmd::LoadSet(..)) { 0x4444_4444 } else { 0x5555_5555 };
        cmds.push((c, self.kick_at()));
        self.packet(&[
            [0x1000_0002, mark, 0x1100_0000, 0x5000_0001],
            [0x8000, 0x4000, 0, 0],
            [0x1300_0000, 0, 0, 0x8000_0000],
        ]);
    }

    /// RenderWorld for the camera `Frame::new` placed: every kick, the trace, the texture
    /// commands. Op 17's request state: a fresh frame (the scratchpad and statics as `new`).
    pub fn render_world(&mut self) -> WorldFrame {
        self.world_mode = true;
        self.cull = true;
        let mut out = WorldFrame::default();
        if let Err(why) = self.world_walk(&mut out) {
            out.refused = Some(why);
        }
        self.take();
        out.kicks = std::mem::take(&mut self.all);
        out.trace = std::mem::take(&mut self.trace);
        out.rendered = std::mem::take(&mut self.rendered);
        out.in_view = self.in_view.clone();
        out.palettes = self.palettes.clone();
        out.lods = self.lods.clone();
        out.clip_word = self.st.clip_word;
        out
    }

    fn fifo_char(&mut self, b: CharBuf, setup: u8, load: bool, cmds: &mut Vec<(TexCmd, usize)>) {
        let c = match (b, load) {
            (CharBuf::Own(x), true) => TexCmd::LoadSet(x, setup),
            (CharBuf::Own(x), false) => TexCmd::SignalSet(x),
            (CharBuf::Phase(p, s), true) => TexCmd::Load(p, s),
            (CharBuf::Phase(p, s), false) => TexCmd::Signal(p, s),
        };
        self.fifo(c, cmds);
    }

    /// A set's buffer for slot `slot` (its own, or `TexPhase[phase][slot]`).
    fn set_buf(&self, k: usize, slot: usize) -> R<CharBuf> {
        let set = &self.world.char_sets[k];
        Ok(match set.buffer {
            Some(b) => CharBuf::Own(b),
            None => CharBuf::Phase(usize::try_from(set.phase).map_err(|_| "a set's phase unread")?, slot),
        })
    }

    fn world_walk(&mut self, out: &mut WorldFrame) -> R<()> {
        // (RemoveEmptyTextureAssetCharacters: the empty sets count nothing below)
        // the fog's colour, through the lens scale, as FOGCOL (SetGSReg 61)
        let fog = self.cam.fog_color();
        let mut f = [fog[0] * 255.0, fog[1] * 255.0, fog[2] * 255.0];
        for k in 0..3 {
            f[k] = f[k] * self.st.lens[k];
            f[k] += self.st.lens[3];
        }
        let rgb = f.map(|x| x as i32 as u32 as u64);
        let data = rgb[2] << 16 | (rgb[0] | rgb[1] << 8);
        self.packet(&[
            [0x1000_0002, 0, 0x1100_0000, 0x5000_0002],
            [0x8001, 0x1000_0000, 0xE, 0],
            [data as u32, (data >> 32) as u32, 61, 0],
        ]);
        // the unit matrix and view 0, CWorld::Update's lights, the camera's block
        self.stack.push(vu0::IDENTITY);
        self.st.vids.push(0);
        let g = self.world.global_light;
        self.cam.global_lights(&g);
        let block: Vec<Q> = self.cam.frame.as_chunks::<4>().0.iter().map(|c| q(*c)).collect();
        for (i, b) in block.iter().enumerate() {
            self.spr.set(crate::spr::FRAME_AT + i as u32, *b);
        }
        self.spr.fifo_kick(crate::spr::FRAME_AT, crate::camera::FRAME_QWC as u32);
        // AlphaEnable(false), UpdateLightTints (the tint switch down: the lens scale only)
        self.ztest_set(true);
        self.draw_chars = true;
        self.fifo(TexCmd::Signal(0, 0), &mut out.cmds);
        if !self.world.render_maps.is_empty() {
            self.shadow_pass()?;
        }
        self.draw_chars = false;
        self.delayed.clear();

        // the grid's ordered walk over the frustum's hull
        let far = self.cam.p[crate::camera::p::FAR];
        let (l, h) = (far * self.cam.tan[0], far * self.cam.tan[1]);
        let m = self.cam.matrix;
        let mut pts = [[0f32; 3]; 6];
        pts[0] = [m[12], m[13], m[14]];
        for (i, c) in [[l, -h, -far], [-l, -h, -far], [l, h, -far], [-l, h, -far]].iter().enumerate() {
            pts[1 + i] = vu0::transform3(&m, c);
        }
        let n = convex_hull_xz(&mut pts, 5);
        let view = [m[12], m[13], m[14]];
        let cells = self.ordered_cells(&view, &pts, n)?;
        let seq = self.walk_atoms(&cells);
        let mut drawn_cells: Vec<usize> = vec![];
        let mut toggles: HashMap<(usize, usize), bool> = HashMap::new();
        let mut props: HashSet<usize> = HashSet::new();
        let mut k = 0;
        while k < seq.len() && seq[k].0 < 3 {
            match seq[k].1 {
                Atom::Cell(c) => {
                    self.render_cell(c, &mut toggles, &mut props)?;
                    drawn_cells.push(c);
                }
                Atom::Node(a) => {
                    // m_applyShadow: off for a moving, lit node that casts a shadow (the player)
                    self.set_apply_shadow_for(a);
                    let node = &self.world.tree.children[a];
                    self.atom_child = Some(a);
                    self.render_atom(node)?;
                }
            }
            k += 1;
        }
        // the character sets in view: the first one's buffer loaded
        let mut visible = vec![];
        if std::env::var_os("MSTART_SETS").is_some() {
            eprintln!("[sets] fov mask {}", self.cam.fov_mask);
        }
        let (found, common) = self.sets_test_fov(&mut visible)?;
        if std::env::var_os("MSTART_SETS").is_some() {
            let n: Vec<usize> = self.world.char_sets.iter().map(|s| s.nodes.len()).collect();
            eprintln!("[sets] visible {:?} nodes {n:?} found {found:?} common {common:?}", visible);
        }
        let mut cur: Option<CharBuf> = None;
        if let Some(k) = found {
            let b = self.set_buf(k, 2)?;
            self.fifo_char(b, 0, true, &mut out.cmds);
            cur = Some(b);
        }
        self.apply_shadow = false;
        let midplane = self.world.no_far_clip != 0 && far != self.cam.p[crate::camera::p::MID];
        let mid = self.cam.p[crate::camera::p::MID];
        while k < seq.len() {
            match seq[k].1 {
                Atom::Cell(c) => {
                    let cell = &self.world.tree.children[c];
                    if !midplane || mid > self.cam.get_z(&[cell.matrix()[12], cell.matrix()[13], cell.matrix()[14]]) - radius(cell) {
                        self.render_cell(c, &mut toggles, &mut props)?;
                        drawn_cells.push(c);
                    }
                }
                Atom::Node(a) => {
                    let node = &self.world.tree.children[a];
                    if !midplane || self.inside_mid_plane(node) || node.flags() & F_APPLY_CLIP == 0 {
                        self.atom_child = Some(a);
                        self.render_atom(node)?;
                    }
                }
            }
            k += 1;
        }
        out.cells_drawn = drawn_cells.len() as u32;
        for &c in &drawn_cells {
            self.render_cell(c, &mut toggles, &mut props)?;
        }
        // (op 17 counts the list entries whose prop the frame stamped)
        out.clutter_drawn = self
            .world
            .cells
            .cells
            .iter()
            .flat_map(|c| c.lists.iter())
            .flat_map(|l| l.items.iter())
            .filter(|id| props.contains(id))
            .count() as u32;
        // the landmarks
        if !self.world.landmarks.is_empty() {
            // the light lists' sizes cleared
            self.shadow_list.clear();
            self.cam.fov_mask = 16175;
            for lm in &self.world.landmarks {
                let f = lm.flags();
                let pos = [lm.matrix()[12], lm.matrix()[13], lm.matrix()[14]];
                self.do_fog = f & F_FOG != 0 && self.cam.test_landmark_fog(&pos, radius(lm));
                self.landmark_enable(lm.params[0x5A] & 4 == 0);
                self.atom_flags = f;
                self.atom_opacity = 1.0;
                self.node(lm, lm, None, 0, 0)?;
            }
            self.cam.fov_mask = 16191;
            self.landmark_enable(false);
        }
        // the characters: each set in view in its buffer (the next one's loaded while this one
        // draws), then the common buffer
        self.draw_chars = true;
        let mut frame = 0usize;
        let mut common_buf: Option<(usize, usize)> = None;
        if let Some(mut it) = found {
            let n = self.world.char_sets.len();
            let mut cur0 = cur.unwrap();
            let mut cur1 = cur0;
            while it != n {
                let nodes = self.world.char_sets[it].nodes.clone();
                loop {
                    it += 1;
                    if it == n || visible[it] != 0 {
                        break;
                    }
                }
                if it != n {
                    cur1 = self.set_buf(it, frame)?;
                    self.fifo_char(cur1, 1 + frame as u8, true, &mut out.cmds);
                } else {
                    common_buf = Some((2, frame));
                    self.fifo(TexCmd::Load(2, frame), &mut out.cmds);
                }
                self.fifo_char(cur0, 0, false, &mut out.cmds);
                for c in nodes {
                    let node = &self.world.tree.children[c];
                    if self.in_view.get(&c).copied().unwrap_or(false) && node.flags() & F_ACTIVE != 0 {
                        self.atom_child = Some(c);
                        self.render_atom(node)?;
                    }
                }
                cur0 = cur1;
                frame ^= 1;
            }
            self.st.global_light_scale = 1.0;
        } else {
            common_buf = Some((2, 0));
            self.fifo(TexCmd::Load(2, 0), &mut out.cmds);
            frame ^= 1;
        }
        // the alpha buffer with the frame's list, loaded
        out.alpha_textures = self.alpha_list();
        self.fifo(TexCmd::Load(11, frame), &mut out.cmds);
        out.delayed = self.delayed.len() as u32;
        if let Some((p, s)) = common_buf
            && (common.is_some() || !self.delayed.is_empty())
        {
            self.fifo(TexCmd::Signal(p, s), &mut out.cmds);
            if let Some(k) = common {
                for c in self.world.char_sets[k].nodes.clone() {
                    self.atom_child = Some(c);
                    self.render_atom(&self.world.tree.children[c])?;
                }
            }
            self.st.apply_local_lights = true;
            self.render_delayed()?;
            self.st.apply_local_lights = false;
            self.st.global_light_scale = 1.0;
        }
        self.atom_child = None;
        self.fifo(TexCmd::Load(12, frame ^ 1), &mut out.cmds);
        self.fifo(TexCmd::Signal(11, frame), &mut out.cmds);
        self.tr(8, None);
        self.alpha_render()?;
        out.result = frame as i32;
        Ok(())
    }

    /// `CCamera::InsideMidPlane(node)`.
    fn inside_mid_plane(&self, n: &Node) -> bool {
        let b = n.bbox();
        let c = [b[0] * 0.5 + b[3] * 0.5, b[1] * 0.5 + b[4] * 0.5, b[2] * 0.5 + b[5] * 0.5];
        let c = vu0::transform3(&n.matrix(), &c);
        let d = self.cam.get_z(&c);
        let s = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
        let r = 0.5 * (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        self.cam.p[crate::camera::p::MID] > d - r
    }

    /// `CPipe::RenderAtom(node)` and `PrepareAtom` for a world entity.
    fn render_atom(&mut self, node: &'a Node) -> R<()> {
        self.tr(1, Some(&node.name));
        // (m_Opacity: the constructor's 1.0 on every node but a ZAnim's faded instance)
        let f = node.flags();
        self.atom_flags = f;
        self.atom_opacity = node.opacity;
        if f & F_HAS_VISUALS == 0 || node.opacity < 0.007_812_5 {
            return Ok(());
        }
        if f & F_APPLY_CLIP != 0 && !self.cam.can_see_region(1 << (f >> 13 & 0x1F)) {
            return Ok(());
        }
        self.cam.fov_mask = if f & F_APPLY_CLIP != 0 { 16191 } else { 16175 };
        self.do_fog = false;
        if f & F_BUMPMAP == 0 || self.draw_chars {
            let pos = [node.matrix()[12], node.matrix()[13], node.matrix()[14]];
            if f & gamez::node::F_LANDMARK != 0 {
                self.cam.fov_mask = 16175;
                self.do_fog = f & F_FOG != 0 && self.cam.test_landmark_fog(&pos, radius(node));
                self.landmark_enable(node.params[0x5A] & 4 == 0);
            } else {
                self.landmark_enable(false);
                self.build_light_map_list(node, self.atom_child)?;
                self.do_fog = f & F_FOG != 0 && self.cam.test_fog(&pos, radius(node));
            }
        }
        if f & F_HAS_MESH != 0 {
            let child = self.atom_child.ok_or("RenderMesh of an atom that is no world child")?;
            return self.render_mesh(child, node, Some(self.world.tree.bbox()), vu0::IDENTITY, 0);
        }
        self.node(node, node, None, 0, 0)
    }

    /// `CPipe::RenderCell(cell)`: the cell's fog from its centre, its clutter lists.
    fn render_cell(&mut self, c: usize, toggles: &mut HashMap<(usize, usize), bool>, props: &mut HashSet<usize>) -> R<()> {
        let cell = &self.world.tree.children[c];
        self.tr(3, Some(&cell.name));
        let b = cell.bbox();
        let center = [b[0] * 0.5 + b[3] * 0.5, b[1] * 0.5 + b[4] * 0.5, b[2] * 0.5 + b[5] * 0.5];
        let g = &self.world.cells;
        self.do_fog = self.cam.test_fog(&center, g.clutter_tol + g.cell_tol);
        if !cell.visuals.is_empty() {
            return Err("a cell with visuals of its own".into());
        }
        for l in 0..2 {
            self.clutter_list(c, l, toggles, props)?;
        }
        Ok(())
    }

    /// `CClutterList::Render(cell)`.
    fn clutter_list(&mut self, c: usize, l: usize, toggles: &mut HashMap<(usize, usize), bool>, props: &mut HashSet<usize>) -> R<()> {
        let world = self.world;
        let g = &world.cells;
        let list = &g.cells[c].lists[l];
        if list.items.is_empty() {
            return Ok(());
        }
        let lights = self.st.apply_local_lights;
        self.st.apply_local_lights = false;
        let m = self.cam.matrix;
        let cam_pos = vu0::transform3(&m, &[0.0, 0.0, 0.0]);
        // a list holding a repelling prop asks the effectors near the cell (TestCellMid: lane M8)
        if list.repel {
            let b = self.world.tree.children[c].bbox();
            let mid = [b[0] + (b[3] - b[0]) * 0.5, b[1] + (b[4] - b[1]) * 0.5, b[2] + (b[5] - b[2]) * 0.5];
            self.clutter.test_cell_mid(&mid, &cam_pos, g.dim);
        }
        let t18 = toggles.entry((c, l)).or_insert(false);
        // the flag at 0x19 is on through both of RenderWorld's cell passes
        let (i0, n) = if *t18 {
            (list.front as usize, list.items.len())
        } else {
            (0, list.front as usize)
        };
        *t18 = !*t18;
        let cell = &self.world.tree.children[c];
        let b = cell.bbox();
        let mut test = true;
        let mut dist = 0.0f32;
        for i in i0..n {
            let id = list.items[i];
            let p = &g.clutter[id];
            if p.fades_out() {
                if test {
                    let mut mid = [b[0] + (b[3] - b[0]) * 0.5, b[1] + (b[4] - b[1]) * 0.5, b[2] + (b[5] - b[2]) * 0.5];
                    mid[1] = cam_pos[1];
                    for k in 0..3 {
                        mid[k] -= cam_pos[k];
                    }
                    let half = 0.707 * g.dim;
                    mid[0] = mid[0].abs();
                    mid[2] = mid[2].abs();
                    mid[0] = if mid[0] > half { mid[0] - half } else { 0.0 };
                    mid[2] = if mid[2] > half { mid[2] - half } else { 0.0 };
                    let len = mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2];
                    dist = len * self.cam.zoom_scale;
                    test = false;
                    if dist > list.max_far {
                        break;
                    }
                }
                if dist > p.far_fade_sq() {
                    break;
                }
            }
            self.clutter(id, &cam_pos, props)?;
        }
        self.st.add_color = [0.0; 3];
        self.st.apply_local_lights = lights;
        Ok(())
    }

    /// `CClutter::Render(pos)`: once a frame, its region and fades, then its node drawn under its
    /// matrix with its colour and inverse scale.
    fn clutter(&mut self, id: usize, pos: &[f32; 3], props: &mut HashSet<usize>) -> R<()> {
        let world = self.world;
        let p = &world.cells.clutter[id];
        let Some((l, mi)) = p.model else {
            return Ok(());
        };
        let node = &self.assets.libs[l].models[mi].node;
        self.tr(5, Some(&node.name));
        if props.contains(&id) {
            return Ok(());
        }
        // the rotation form's ClutterTick (lane M8: the effectors pushing it, its animation's
        // lean; the node drawn is always the prop's own)
        if p.quat() {
            self.clutter.clutter_tick(id, p);
        }
        let w = p.word();
        if w & (1 << 6) != 0 && !self.cam.can_see_region(1 << (w >> 7 & 0x1F)) {
            return Ok(());
        }
        let mut scale = 1.0f32;
        if w & 1 != 0 || w & 4 != 0 {
            let t = p.translate();
            let d = [pos[0] - t[0], pos[1] - t[1], pos[2] - t[2]];
            let len = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let dist = len * self.cam.zoom_scale;
            if w & 1 != 0 {
                let far = p.f(0x44);
                if dist >= far {
                    return Ok(());
                }
                if dist > p.f(0x40) {
                    scale = p.f(0x48) * (far - dist);
                    if scale < 0.008 {
                        return Ok(());
                    }
                }
            }
            if w & 4 != 0 {
                let flip = w & (1 << 12) != 0;
                let fin = p.f(0x50);
                let lim = if flip { -fin } else { fin };
                if dist <= lim {
                    return Ok(());
                }
                let end = p.f(0x54);
                if dist < end {
                    if flip {
                        scale *= p.f(0x58) * (fin + dist);
                    } else {
                        scale *= 1.0 - p.f(0x58) * (end - dist);
                    }
                    if scale < 0.008 {
                        return Ok(());
                    }
                }
            }
        }
        let mm = clutter_matrix(p, self.clutter.row1(id, p));
        let top = vu0::mul(&self.top(), &mm);
        self.stack.push(top);
        let col = u32::from_le_bytes(p.raw[0x5C..0x60].try_into().unwrap());
        let s = 1.0f32 / 255.0;
        self.st.add_color = [
            s * ((col & 0xFF_0000) >> 16) as f32,
            s * ((col & 0xFF00) >> 8) as f32,
            s * (col & 0xFF) as f32,
        ];
        self.st.global_light_scale = p.scale_inverse();
        self.atom_flags = node.flags();
        self.atom_opacity = if scale < 1.0 { scale } else { 1.0 };
        if scale < 1.0 {
            self.node_opacity = Some(scale);
        }
        if node.flags() & F_HAS_MESH != 0 {
            self.tr(4, Some(&node.name));
            return Err("RenderMesh (a clutter mesh): not written".into());
        }
        self.node(node, node, None, 0, 0)?;
        props.insert(id);
        self.st.global_light_scale = 1.0;
        self.stack.pop();
        Ok(())
    }

    /// `CAlpha::Insert(d)`: the record into the draw list by range, deepest first, the walk from
    /// the last insert.
    pub(super) fn alpha_insert(&mut self, d: usize) {
        if self.first_alpha_add {
            self.first_alpha_add = false;
            self.last_insert = 0;
        }
        let r = |s: &Self, i: usize| s.alpha[s.draw_list[i]].range;
        let dr = self.alpha[d].range;
        let e = self.draw_list.len();
        let mut it = self.last_insert;
        if it == 0 {
            while it != e && dr < r(self, it) {
                it += 1;
            }
        } else if !(dr < r(self, it)) {
            while it != 0 {
                if dr <= r(self, it) {
                    break;
                }
                it -= 1;
            }
            if !(dr < r(self, 0)) {
                it = 0;
            } else {
                it += 1;
            }
        } else {
            while it != e && dr < r(self, it) {
                it += 1;
            }
        }
        self.draw_list.insert(it, d);
        self.last_insert = it;
    }

    /// The alpha pass's per-frame texture list, visual by visual in the order RenderVisual added it.
    fn alpha_list(&self) -> Vec<AlphaTex> {
        // GenerateLightList's search: every visual of the world's tree (cells left out), after the
        // landmarks were taken out; a transparent one had its mip levels appended
        let mut searched = HashSet::new();
        for c in &self.world.tree.children {
            if c.ty() == 10 {
                continue;
            }
            c.walk(&mut |n: &Node| {
                for v in &n.visuals {
                    let f = v.borrow().flags;
                    if f & 1 != 0 && f & 0x100 == 0 {
                        searched.insert(std::rc::Rc::as_ptr(v) as usize);
                    }
                }
            });
        }
        let mut out = vec![];
        let mut extra = self.alpha_extra.iter().peekable();
        for (ki, k) in self.alpha.iter().enumerate() {
            while let Some((at, t)) = extra.peek()
                && *at <= ki
            {
                out.push(AlphaTex {
                    textures: t.clone(),
                    searched: false,
                    material: None,
                });
                extra.next();
            }
            let v = k.vis.borrow();
            let h = head_of(&v);
            let mut textures = v.textures.clone();
            textures.extend(v.detail_tex.iter().flatten().copied());
            let material = if h.material != 0 {
                self.world.materials.get(h.material as usize - 1).and_then(|b| b.tex)
            } else {
                None
            };
            out.push(AlphaTex {
                textures,
                searched: searched.contains(&(std::rc::Rc::as_ptr(&k.vis) as usize)),
                material,
            });
        }
        for (_, t) in extra {
            out.push(AlphaTex {
                textures: t.clone(),
                searched: false,
                material: None,
            });
        }
        out
    }

    /// `CAlpha::Render` over the draw list.
    fn alpha_render(&mut self) -> R<()> {
        self.ztest_set(false); // AlphaEnable(true)
        self.st.apply_multipass = true;
        self.landmark_enable(false);
        let order = std::mem::take(&mut self.draw_list);
        let kept = std::mem::take(&mut self.alpha);
        let mut depth = if order.is_empty() { 0.0 } else { self.draw_prep() };
        for &i in &order {
            let d = &kept[i];
            if !(depth <= d.range) {
                depth = self.draw_range(depth, d.range)?;
            }
            self.st.lighting = d.lighting;
            self.st.fog_enable = d.fog;
            self.st.add_color = d.add_color;
            self.st.vids.push(d.vid);
            self.node_setup(d.atom.flags(), d.atom.shade, &d.node, &d.m);
            if self.st.apply_local_lights {
                self.local_lights(&d.node, &d.bbox)?;
            }
            self.lights_packet(&d.node, d.fov, d.opacity)?;
            self.st.global_light_scale = d.light_scale;
            self.tr(7, None);
            self.vu_update(&d.vis.borrow())?;
            self.take();
            self.st.vids.pop();
        }
        if order.is_empty() {
            self.draw_all()?;
        } else {
            self.st.global_light_scale = 1.0;
            self.draw_flush()?;
        }
        self.st.global_light_scale = 1.0;
        self.st.add_color = [0.0; 3];
        self.ztest_set(true); // AlphaEnable(false)
        self.st.apply_multipass = true;
        self.first_alpha_add = true;
        Ok(())
    }
}

/// `CClutter::GetMatrix`: its matrix, or in the rotation form the product of its two rotations
/// (row 1's times row 0's, `CQuat::Mul` on the port's libvu0), normalised, as a matrix, scaled by
/// row 2's w unless 1, translated by row 2.
fn clutter_matrix(p: &gamez::grid::Clutter, row1: [f32; 4]) -> M44 {
    let row = |r: usize| if r == 1 { row1 } else { [p.f(16 * r), p.f(16 * r + 4), p.f(16 * r + 8), p.f(16 * r + 12)] };
    if !p.quat() {
        let mut m = [0f32; 16];
        for (i, v) in m.iter_mut().enumerate() {
            *v = p.f(4 * i);
        }
        return m;
    }
    let (a, b) = (row(1), row(0));
    // sceVu0OuterProduct(out, a, b)
    let mut o = [
        a[1] * b[2] - b[1] * a[2],
        a[2] * b[0] - b[2] * a[0],
        a[0] * b[1] - b[0] * a[1],
        0.0f32,
    ];
    let t: [f32; 4] = std::array::from_fn(|i| a[i] * b[3]);
    for i in 0..4 {
        o[i] += t[i];
    }
    let t: [f32; 4] = std::array::from_fn(|i| b[i] * a[3]);
    for i in 0..4 {
        o[i] += t[i];
    }
    let dot = {
        let (x, y, z) = (a[0] * b[0], a[1] * b[1], a[2] * b[2]);
        (x + y) + z
    };
    o[3] -= t[3] + dot;
    // Normalize
    let ww = o[3];
    let inner = {
        let (x, y, z) = (o[0] * o[0], o[1] * o[1], o[2] * o[2]);
        (x + y) + z
    };
    let s = 1.0 / (ww * ww + inner).sqrt();
    let qn: [f32; 4] = std::array::from_fn(|i| o[i] * s);
    // ToMatrix into the unit matrix
    let v2 = [qn[0] + qn[0], qn[1] + qn[1], qn[2] + qn[2]];
    let w = qn[3];
    let xx = qn[0] * v2[0];
    let yy = qn[1] * v2[1];
    let xy = qn[0] * v2[1];
    let zz = qn[2] * v2[2];
    let wx = w * v2[0];
    let yz = qn[1] * v2[2];
    let xz = qn[2] * v2[0];
    let wy = w * v2[1];
    let wz = w * v2[2];
    let mut m = vu0::IDENTITY;
    m[0] = 1.0 - yy - zz;
    m[1] = xy + wz;
    m[2] = xz - wy;
    m[4] = xy - wz;
    m[5] = 1.0 - zz - xx;
    m[6] = yz + wx;
    m[8] = xz + wy;
    m[9] = yz - wx;
    m[10] = 1.0 - xx - yy;
    let r2 = row(2);
    if r2[3] != 1.0 {
        let k = r2[3];
        let mut sm = vu0::IDENTITY;
        sm[0] = k;
        sm[5] = k;
        sm[10] = k;
        m = vu0::mul(&sm, &m);
    }
    m[12] = r2[0];
    m[13] = r2[1];
    m[14] = r2[2];
    m
}
