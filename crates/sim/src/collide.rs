//! The world's collision queries (lane S3): `CWorld::GetIntersect`/`GetAltitude` and the delayed
//! sets' `CGrid::GetIntersectBatch` over the loaded world -- the grid's cells a ray crosses
//! (grid_main.cpp's traversal), each cell's props with collision (its second clutter list) under
//! their matrices and its atoms' nodes (grid_di.cpp's `NodeGetIntersect`/`NodeGetIntersectBatch`),
//! each polygon tested by the game's own VU0 micro programs (int_shapes.cpp: the plane at 0x70,
//! the edges at 0x10/0x20, the hit back to the world at 0x80) on the `vu` interpreter. Held to
//! the port's `[di]` lines (`PLAT_DI_TRACE=1`: every grid query of the mission, its hits).
//!
//! **What is the world here**: LoadWorld's ([`gamez::world::World`]): the cells, their atoms (the
//! world's children) and DI clutter. The mission's own nodes (the SEALs, the vehicles, the pickups:
//! LoadVehicles' and the entities') are not in it -- a set that would hit one, or that names one to
//! ignore, is answered without it, and a comparison names the node it could not find.
//!
//! **Refused** ([`Refused`]): a prop in the rotation form (`CClutter::GetMatrix`'s quaternion: not
//! written), a sphere set (type 4) in `batch`, a character's box. Lane S26: a sphere set with bit 19
//! over the mission's characters the caller places (`proximity`, [`Character`]: the world's nodes
//! carry no node extension); one without bit 19 refused. Under the camera's collision flag
//! (`cameraCollideFlagRequired`) a polygon's material is tested for VOLUMETRIC through
//! [`crate::material`] when given (counted in `camera_material` when not).

use crate::body::Vu0;
use gamez::node::Node;
use gamez::world::{Assets, World};
use pkt::vu0::{self as m, M44};
use std::collections::HashSet;

/// A hit (`IntersectStruct`): the point and normal in the world, the polygon (its node and index
/// in the node's `m_di`, its flag word).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub pos: [f32; 3],
    pub norm: [f32; 3],
    /// The polygon's tag_DI_HEAD flag word (offset 8).
    pub flags: u32,
    pub index: usize,
    /// The hit node's name (`m_name`).
    pub node: Vec<u8>,
    /// The node itself (for the caller's own tests: its matrix chain is not kept).
    pub node_ptr: *const Node,
    /// `CNode::BuildMTW` of the hit node (its matrices up to the world's child, leaf first: `m =
    /// node * m` from the unit matrix); `None` for a prop's model node (its parents never reach the
    /// world: BuildMTW answers none).
    pub mtw: Option<M44>,
    /// The polygon's points (its node's frame).
    pub points: Vec<[f32; 4]>,
}

impl Hit {
    /// `m_ditype`'s neighbours: `m_material` (8 bits at 10).
    pub fn material(&self) -> u32 {
        (self.flags >> 10) & 0xFF
    }
    /// `m_bits28` (SOCOM II's three bits at 28: the hit's kind for the SEAL's stop test).
    pub fn bits28(&self) -> u32 {
        (self.flags >> 28) & 7
    }
    pub fn appflags(&self) -> u32 {
        (self.flags >> 20) & 7
    }
}

/// Lane S26: a character in the grid (the mission's own node: a SEAL's, `CZSealBody::PostCreateSeal`'s
/// box (-12, 0, -14)..(12, 20, 14) with its node extension set): its name, its node's matrix (the
/// rows the axes, `crate::throw::node_matrix`), its box, whether its node is active.
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub name: Vec<u8>,
    pub m: M44,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub active: bool,
}

impl Character {
    /// A SEAL's node at a place and quaternion (PostCreateSeal's box).
    pub fn seal(name: &[u8], quat: &[f32; 4], pos: [f32; 3]) -> Character {
        Character {
            name: name.to_vec(),
            m: crate::throw::node_matrix(quat, pos),
            min: [-12.0, 0.0, -14.0],
            max: [12.0, 20.0, 14.0],
            active: true,
        }
    }

    /// `GetBBox()->GetCenter` taken to the world (`TransformToWorld`: the node's matrix -- a world
    /// child's): RegisterNextHit's far end.
    pub fn center_w(&self) -> [f32; 3] {
        let c: [f32; 3] = std::array::from_fn(|i| (self.min[i] + self.max[i]) * 0.5);
        crate::throw::transform(&self.m, c)
    }
}

/// A query (`DiIntersect`): its type (2 a ray, 1 a point's altitude), whether characters are hit
/// (bits 16 and 17 of the first word), its tail and tip, its buffer, the node it ignores.
#[derive(Clone, Debug)]
pub struct Set {
    pub word0: u32,
    pub tail: [f32; 3],
    pub tip: [f32; 3],
    pub buf: usize,
    /// `m_mask` (SetMask: the low bit forced on, none every bit): the regions a batch set searches.
    pub mask: u32,
    /// `m_Node`: ignored. `Some(name)` for a node this world does not hold (a SEAL's).
    pub ignore: Option<Vec<u8>>,
    pub hits: Vec<Hit>,
}

impl Set {
    pub fn ty(&self) -> u32 {
        self.word0 & 0x7FFF
    }
    pub fn ray_chars(&self) -> bool {
        self.word0 & (1 << 16) != 0
    }
    pub fn alt_chars(&self) -> bool {
        self.word0 & (1 << 17) != 0
    }
    /// `GetNearestIntersect`: the hit nearest the tail, the later of equals.
    pub fn nearest(&self) -> Option<&Hit> {
        let d2 = |h: &Hit| {
            let d = [h.pos[0] - self.tail[0], h.pos[1] - self.tail[1], h.pos[2] - self.tail[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        };
        let mut best = self.hits.first()?;
        let mut bd = d2(best);
        for h in &self.hits[1..] {
            let d = d2(h);
            if d <= bd {
                bd = d;
                best = h;
            }
        }
        Some(best)
    }
    /// `GetHighestAltitude(p, alt)`: the highest hit no more than `alt` over `p`.
    pub fn highest(&self, p: [f32; 3], alt: f32) -> Option<&Hit> {
        let top = p[1] + alt;
        let mut best: Option<&Hit> = None;
        for h in &self.hits {
            if h.pos[1] <= top {
                match best {
                    Some(b) if !(h.pos[1] > b.pos[1]) => {}
                    _ => best = Some(h),
                }
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    QuatClutter,
    Sphere,
    CharacterBox,
}

const F_ACTIVE: u32 = 1;
const F_HAS_DI: u32 = 1 << 12;
const F_USE_PARENT_BBOX: u32 = 1 << 30;

/// `func_003084F0`: no translation and a unit diagonal, compared as bits.
fn is_identity(mx: &M44) -> bool {
    mx[12].to_bits() == 0
        && mx[13].to_bits() == 0
        && mx[14].to_bits() == 0
        && mx[0].to_bits() == 0x3F80_0000
        && mx[5].to_bits() == 0x3F80_0000
        && mx[10].to_bits() == 0x3F80_0000
}

/// `func_003124F0`: whether a segment surely misses the node's box (none for a node that uses its
/// parent's).
fn seg_misses(n: &Node, a: &[f32; 3], b: &[f32; 3]) -> bool {
    if n.flags() & F_USE_PARENT_BBOX != 0 {
        return false;
    }
    let bb = n.bbox();
    (0..3).any(|k| (a[k] < bb[k] && b[k] < bb[k]) || (a[k] > bb[3 + k] && b[k] > bb[3 + k]))
}

/// `GridCellIndex`.
fn cell_index(v: f32, o: f32, inv: f32, n: i32) -> i32 {
    ((inv * (0.0001 + (v - o))) as i32).max(0).min(n - 1)
}

/// The grid's traversal state (`CGrid`'s m_Pnts, m_Edge, the indices).
#[derive(Default)]
struct Trav {
    line: bool,
    pnts: Vec<[f32; 3]>,
    edge: Vec<[f32; 2]>, // x, z
    ix: i32,
    iz: i32,
    ixb: i32,
    izb: i32,
    xx: i32,
    zz: i32,
    iz_start: i32,
    iz_next_row: i32,
    iz_dir: i32,
    row_in: bool,
    cur_out: bool,
}

/// Lane S30: a character's whole node tree in the grid (`CZSealBody`'s node: its matrix the body's place
/// and quaternion, each bone's node as OrientParts left it, the held weapon's model under the hand): its
/// cells (`gridAddNodeToGrids` over its box) -- in the cells' lists after the cell's own node, the last
/// moved first (`Collide::chars`' order).
#[derive(Clone, Debug)]
pub struct CharAtom {
    pub node: Node,
    /// [x0, x1, z0, z1] (`char_cells`).
    pub cells: [i32; 4],
}

/// The world's collision, over one loaded world.
pub struct Collide<'w> {
    pub world: &'w World,
    pub assets: &'w Assets,
    stack: Vec<M44>,
    t: Trav,
    /// `cameraCollideFlagRequired`.
    pub camera_flag: bool,
    /// The mission's materials (the camera's flag tests VOLUMETRIC): without them such polygons
    /// are counted in `camera_material`.
    pub materials: Option<&'w crate::material::Materials>,
    /// Polygons the camera's flag passed without the material's VOLUMETRIC test (not read here).
    pub camera_material: std::cell::Cell<usize>,
    pub refused: Option<Refused>,
    /// Cell marks a batch set made outside the batch's box (written past CellCheck by the game).
    pub stray_marks: usize,
    /// The node matrices from the world's child down to the node being walked (none for a prop).
    chain: Vec<M44>,
    in_world: bool,
    /// Lane S30: the characters the rays and altitudes walk (`set_chars`), in their cells' list order.
    pub chars: Vec<CharAtom>,
    char_seen: HashSet<usize>,
    /// (lane pplayer10) Hits on a ladder's polygon (application flags' low three bits 2: CanTraverse(2))
    /// over every query this collision answered -- the held wall hit `m_1090` CanClimbLadder reads is
    /// one of the SEAL's hits, so with none here it is no ladder's.
    pub ladder_hits: usize,
    /// (lane aibody23) the asking SEAL's own world child: its sets' `m_Node` (SealGetAltitude's
    /// `di->m_Node = seal->GetNode()`, the wall and step probes' the same) -- never met by its own walks
    pub own: Option<usize>,
    /// (lane n50) the world children the `chars` stand for (a SEAL's body is ONE node in the game: its world child,
    /// linked into the cells' lists -- `walk_chars`' atoms): walked only as the character, never again as a world
    /// atom (whose bones carry no PERSON material and no owner: cb-die-1 1623, bravo1's world copy listed first at
    /// the same distance stopped the round)
    pub stand_ins: HashSet<usize>,
}

impl<'w> Collide<'w> {
    fn mtw(&self) -> Option<M44> {
        if !self.in_world {
            return None;
        }
        let mut mm = m::IDENTITY;
        for x in self.chain.iter().rev() {
            mm = m::mul(x, &mm);
        }
        Some(mm)
    }

    pub fn new(world: &'w World, assets: &'w Assets) -> Collide<'w> {
        Collide {
            world,
            assets,
            stack: vec![],
            t: Trav::default(),
            camera_flag: false,
            materials: None,
            camera_material: Default::default(),
            refused: None,
            stray_marks: 0,
            chain: vec![],
            in_world: false,
            chars: vec![],
            char_seen: HashSet::new(),
            ladder_hits: 0,
            own: None,
            stand_ins: HashSet::new(),
        }
    }

    /// Lane S30: the characters a walk meets, each node tree with its matrices set, in their cells' list
    /// order (the last moved first): each one's cells from its node's box through its matrix.
    pub fn set_chars(&mut self, nodes: Vec<Node>) {
        self.chars = nodes
            .into_iter()
            .map(|n| {
                let b = n.bbox();
                let c = Character {
                    name: n.name.clone(),
                    m: n.matrix(),
                    min: [b[0], b[1], b[2]],
                    max: [b[3], b[4], b[5]],
                    active: n.flags() & F_ACTIVE != 0,
                };
                CharAtom { cells: self.char_cells(&c), node: n }
            })
            .collect();
    }

    /// `CBBox::GetIntersect(a, b, out, out2, flag)` on VU0's program at 0x30: whether the segment meets
    /// the box (the answer's w 1.0); the box's w word 0 with the flag, 0xE0 without.
    fn bbox_hits(vu: &mut vu::Vu1, bb: &[f32; 6], a: &[f32; 3], b: &[f32; 3], flag: bool) -> bool {
        vu.state.vf[1] = [a[0].to_bits(), a[1].to_bits(), a[2].to_bits(), 1f32.to_bits()];
        vu.state.vf[2] = [b[0].to_bits(), b[1].to_bits(), b[2].to_bits(), 1f32.to_bits()];
        vu.state.vf[3] = [bb[0].to_bits(), bb[1].to_bits(), bb[2].to_bits(), 0];
        vu.state.vf[4] = [bb[3].to_bits(), bb[4].to_bits(), bb[5].to_bits(), if flag { 0 } else { 0xE0 }];
        let _ = vu.run(0x30 / 8);
        f32::from_bits(vu.state.vf[10][3]) == 1.0
    }

    /// `CDIBBox::GetIntersect` (the segment already in vf1/vf2, LoadTipAndTail's): the six faces' rejection,
    /// then the box program at 0x30 -- the hit (vf10) and its normal (vf30) when the answer's w is not 0.
    fn dibox(vu: &mut vu::Vu1, bb: &[f32; 6], mtail: &[f32; 3], mtip: &[f32; 3], backface48: bool) -> Option<([u32; 4], [u32; 4])> {
        let out = |k: usize| (mtail[k] < bb[k] && mtip[k] < bb[k]) || (mtail[k] > bb[3 + k] && mtip[k] > bb[3 + k]);
        if out(0) || out(1) || out(2) {
            return None;
        }
        vu.state.vf[3] = [bb[0].to_bits(), bb[1].to_bits(), bb[2].to_bits(), 0];
        vu.state.vf[4] = [bb[3].to_bits(), bb[4].to_bits(), bb[5].to_bits(), if backface48 { 0 } else { 224 }];
        let _ = vu.run(0x30 / 8);
        let is = vu.state.vf[10];
        if f32::from_bits(is[3]) == 0.0 {
            return None;
        }
        Some((is, vu.state.vf[30]))
    }

    /// Whether a node of that name is in this world (its tree or a library model's): a hit on
    /// any other is the mission's (a SEAL's, an entity's).
    pub fn knows(&self, name: &[u8]) -> bool {
        let mut found = false;
        self.world.tree.walk(&mut |n| found |= n.name == name);
        for l in &self.assets.libs {
            for m in &l.models {
                if !found {
                    m.node.walk(&mut |n| found |= n.name == name);
                }
            }
        }
        found
    }

    fn top(&self) -> &M44 {
        self.stack.last().unwrap()
    }

    /// `CStack::Multiply(m, true)`.
    fn push_mul(&mut self, mx: &M44) {
        let t = m::mul(self.top(), mx);
        self.stack.push(t);
    }

    // ---- grid_main.cpp's traversal ----

    fn set_extents(&mut self, pnts: &[[f32; 3]], line: bool) {
        let g = &self.world.cells;
        let t = &mut self.t;
        t.line = line;
        let n = pnts.len().min(5);
        t.pnts = pnts[..n].to_vec();
        t.ix = cell_index(pnts[0][0], g.origin[0], g.inv, g.cx);
        t.ixb = t.ix;
        t.iz = cell_index(pnts[0][2], g.origin[2], g.inv, g.cy);
        t.izb = t.iz;
        for p in &pnts[..n] {
            let ix = cell_index(p[0], g.origin[0], g.inv, g.cx);
            let iz = cell_index(p[2], g.origin[2], g.inv, g.cy);
            t.ix = t.ix.min(ix);
            t.iz = t.iz.min(iz);
            t.ixb = t.ixb.max(ix);
            t.izb = t.izb.max(iz);
        }
        t.ixb += 1;
        t.izb += 1;
    }

    /// `SetTraversalBoundary(pnts, n, line)`.
    fn set_boundary(&mut self, pnts: &[[f32; 3]], line: bool) {
        self.set_extents(pnts, line);
        if pnts.len() == 1 {
            return;
        }
        let t = &mut self.t;
        let n = t.pnts.len();
        t.edge = vec![[0.0; 2]; n];
        for i in 0..n {
            let j = (i + 1) % n;
            let mut ez = t.pnts[i][0] - t.pnts[j][0];
            let mut ex = t.pnts[j][2] - t.pnts[i][2];
            let len = (ex * ex + ez * ez).sqrt();
            if len != 0.0 {
                let l = 1.0 / len;
                ez *= l;
                ex *= l;
            }
            t.edge[i] = [ex, ez];
        }
    }

    /// `gridCellOut(x, z)`.
    fn cell_out(&mut self, x: i32, z: i32) -> bool {
        let g = &self.world.cells;
        let t = &mut self.t;
        t.cur_out = false;
        let n = t.pnts.len();
        if n == 1 || (n == 2 && !t.line) {
            return false;
        }
        let half = 0.5 * g.dim;
        let cx = half + (g.origin[0] + x as f32 * g.dim);
        let cz = half + (g.origin[2] + z as f32 * g.dim);
        t.cur_out = true;
        for i in 0..n {
            let dx = cx - t.pnts[i][0];
            let dz = cz - t.pnts[i][2];
            let d = dx * t.edge[i][0] + dz * t.edge[i][1];
            if d < -g.cell_tol {
                return true;
            }
            if t.line && !(d <= g.cell_tol) {
                return true;
            }
        }
        t.cur_out = false;
        if n > 2 {
            t.row_in = true;
        }
        false
    }

    /// `gridGetNextIndex`.
    fn next_index(&mut self) -> bool {
        let t = &mut self.t;
        if t.pnts.len() > 2 {
            if !t.cur_out && t.zz < t.iz_next_row {
                t.iz_next_row = t.zz;
            }
            if t.iz_dir < 0 {
                if !t.cur_out && t.zz > t.iz {
                    t.zz -= 1;
                    return true;
                }
                t.zz = t.iz_start;
                t.iz_dir = 1;
                t.cur_out = false;
            }
            if (!t.row_in || !t.cur_out) && t.zz < t.izb - 1 {
                t.zz += 1;
                return true;
            }
            if t.xx < t.ixb - 1 {
                t.xx += 1;
                if t.iz_next_row == t.izb {
                    t.zz = t.iz;
                    t.iz_dir = 1;
                } else {
                    t.zz = t.iz_next_row;
                    if t.zz > t.iz {
                        t.zz -= 1;
                    }
                    t.iz_dir = -1;
                }
                t.iz_next_row = t.izb;
                t.iz_start = t.zz;
                t.row_in = false;
                return true;
            }
            t.row_in = false;
            t.cur_out = true;
        } else {
            if t.zz < t.izb - 1 {
                t.zz += 1;
                return true;
            }
            if t.xx < t.ixb - 1 {
                t.xx += 1;
                t.zz = t.iz;
                t.row_in = false;
                return true;
            }
        }
        false
    }

    /// `gridGetAtomBasePtr(x, z)`'s cell, clamped.
    fn cell_at(&self, x: i32, z: i32) -> usize {
        let g = &self.world.cells;
        let x = x.max(0).min(g.cx - 1);
        let z = z.max(0).min(g.cy - 1);
        (x + z * g.cx) as usize
    }

    /// A cell's atoms in list order: the cell's own (its node) then the world children linked
    /// after it -- each as a world child index.
    fn atoms(&self, c: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(c).chain(self.world.cells.cells[c].atoms.iter().copied())
    }

    /// `StartTraversal` and `GetNextAtom` to the end: the atoms in walk order (each node once a
    /// walk -- the tick), as (cell index, world child index).
    fn walk(&mut self) -> Vec<(usize, usize)> {
        let t = &mut self.t;
        t.xx = t.ix;
        t.zz = t.iz;
        t.iz_start = t.zz;
        t.iz_next_row = t.izb;
        t.zz -= 1;
        t.row_in = false;
        t.cur_out = true;
        t.iz_dir = 1;
        let mut seen = HashSet::new();
        let mut out = vec![];
        while self.next_index() {
            let (x, z) = (self.t.xx, self.t.zz);
            if self.cell_out(x, z) {
                continue;
            }
            let c = self.cell_at(x, z);
            let list: Vec<usize> = self.atoms(c).collect();
            for a in list {
                let n = &self.world.tree.children[a];
                // (lane n50) a SEAL's world child (`World::clones`) is met only as a character (`chars`, the caller's bodies
                // with their materials): the grid's atom for it is where `enter_world` linked it, never moved here (the
                // game's SetMatrix relinks it every tick), and walked raw it has no PERSON material -- corpseC 1965, a
                // relinked body raised SEAL 4's altitude 9.6 units. Control N64_SEAL_ATOMS=1 (delete at merge)
                if a != c && self.world.clones.contains_key(&a) && !seal_atoms() {
                    continue;
                }
                if n.flags() & F_ACTIVE != 0 && seen.insert(a) {
                    out.push((c, a));
                }
            }
        }
        out
    }

    /// A clutter prop's DI node and matrix (`CClutter::GetMatrix`, the matrix form).
    fn clutter(&mut self, i: usize) -> Option<(&'w Node, M44)> {
        let c = &self.world.cells.clutter[i];
        if c.quat() {
            self.refused.get_or_insert(Refused::QuatClutter);
            return None;
        }
        let (l, mi) = c.model?;
        let node = &self.assets.libs.get(l)?.models.get(mi)?.node;
        let mx: M44 = std::array::from_fn(|k| c.f(4 * k));
        Some((node, mx))
    }

    /// The cell's DI props (its second clutter list), each with its matrix.
    fn cell_props(&mut self, c: usize) -> Vec<(&'w Node, M44)> {
        let items = self.world.cells.cells[c].lists[1].items.clone();
        items.iter().filter_map(|&i| self.clutter(i)).collect()
    }

    // ---- the polygon on VU0 (int_shapes.cpp) ----

    /// `LoadTipAndTail`: the model-space tip into vf1 (w 1), the tail into vf2 (w the back-face mask).
    fn load_tip_tail(vu: &mut vu::Vu1, mtail: &[f32; 3], mtip: &[f32; 3], mask: u32) {
        vu.state.vf[1] = [mtip[0].to_bits(), mtip[1].to_bits(), mtip[2].to_bits(), 1f32.to_bits()];
        vu.state.vf[2] = [mtail[0].to_bits(), mtail[1].to_bits(), mtail[2].to_bits(), mask];
    }

    fn q(p: &[f32; 4]) -> [u32; 4] {
        [p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), p[3].to_bits()]
    }

    /// `CDIPoly::GetIntersect` (the plane loaded): the hit quadword and the normal quadword, or
    /// none. `pts` is the polygon's points; the edge loop's last turn loads the quadword PAST them (the
    /// do-while runs n times from p[1]: p[n] is the next allocation's bytes) -- measured on the corpus
    /// to change nothing (any `past` gives the same 40,913 answers), so a zero stands in.
    fn poly(vu: &mut vu::Vu1, pts: &[[f32; 4]], past: [f32; 4]) -> Option<([u32; 4], [u32; 4])> {
        let n = pts.len();
        let at = |k: usize| if k < n { pts[k] } else { past };
        vu.state.vf[4] = Self::q(&at(n - 1));
        vu.state.vf[5] = Self::q(&at(0));
        vu.run(0x10 / 8).ok()?;
        let mut is = vu.state.vf[29];
        let mut norm = [0u32; 4];
        if is[3] == 0 || is[3] == 0x8000_0000 {
            return None;
        }
        for k in 1..=n {
            for l in 0..3 {
                vu.state.vf[4][l] = (f32::from_bits(vu.state.vf[5][l]) + 0.0).to_bits();
            }
            vu.state.vf[5] = Self::q(&at(k));
            vu.run(0x20 / 8).ok()?;
            is = vu.state.vf[29];
            norm = vu.state.vf[3];
            if is[3] == 0 || is[3] == 0x8000_0000 {
                return None;
            }
        }
        Some((is, norm))
    }

    /// The hit taken to the world: the stack's top into vf4-vf7, the hit and normal into vf27/vf26,
    /// the program at 0x80.
    fn to_world(vu: &mut vu::Vu1, top: &M44, is: [u32; 4], norm: [u32; 4]) -> ([f32; 3], [f32; 3]) {
        for r in 0..4 {
            vu.state.vf[4 + r] = std::array::from_fn(|k| top[4 * r + k].to_bits());
        }
        vu.state.vf[27] = is;
        vu.state.vf[26] = norm;
        let _ = vu.run(0x80 / 8);
        let a = vu.state.vf[27];
        let b = vu.state.vf[26];
        (
            [f32::from_bits(a[0]), f32::from_bits(a[1]), f32::from_bits(a[2])],
            [f32::from_bits(b[0]), f32::from_bits(b[1]), f32::from_bits(b[2])],
        )
    }

    /// `PolyCollides`.
    fn poly_collides(&self, flags: u32) -> bool {
        let cam = (flags >> 18) & 3;
        if self.camera_flag {
            if cam & 2 != 0 {
                return false;
            }
            // GetMaterialEx(m_material): the raw index (0 is the default's copy)
            match self.materials {
                Some(m) => !m.ex(((flags >> 10) & 0xFF) as usize).volumetric,
                None => {
                    self.camera_material.set(self.camera_material.get() + 1);
                    true
                }
            }
        } else {
            cam & 1 == 0
        }
    }

    /// `LoadPlaneVU0`: the first three points, the program at 0x70.
    fn load_plane(vu: &mut vu::Vu1, pts: &[[f32; 4]]) {
        for k in 0..3 {
            vu.state.vf[4 + k] = Self::q(&pts.get(k).copied().unwrap_or([0.0; 4]));
        }
        let _ = vu.run(0x70 / 8);
    }

    // ---- grid_di.cpp's walks ----

    /// A DI's intersection: a polygon's on VU0, a box DI's (lane S30: type 3, a character's bone --
    /// `SetDIBBox`, its node's own box) through CDIBBox::GetIntersect.
    fn di_hit(vu: &mut vu::Vu1, node: &Node, d: &gamez::node::Di, flags: u32, mtail: &[f32; 3], mtip: &[f32; 3]) -> Option<([u32; 4], [u32; 4])> {
        if flags & 3 == 3 && d.points.is_empty() {
            return Self::dibox(vu, &node.bbox(), mtail, mtip, false);
        }
        Self::poly(vu, &d.points, [0.0; 4])
    }

    /// `CGrid::NodeGetIntersect` (the single walk): `root` the atom's node (`m_node`).
    fn node_get<'n>(&mut self, vu: &mut vu::Vu1, node: &'n Node, root: &'n Node, s: &mut Set, ignore: *const Node) {
        if node.flags() & F_ACTIVE == 0 || node.flags() & F_HAS_DI == 0 {
            return;
        }
        if !s.ray_chars() && root.character {
            return;
        }
        if std::ptr::eq(node, ignore) {
            return;
        }
        let mx = node.matrix();
        self.chain.push(mx);
        let identity = is_identity(&mx);
        if !identity {
            self.push_mul(&mx);
        }
        let inv = m::inverse_uniform_scale(self.top());
        let mtail = m::transform3(&inv, &s.tail);
        let mtip = m::transform3(&inv, &s.tip);
        let mut skip = false;
        if seg_misses(node, &mtip, &mtail) {
            skip = true;
        } else if root.character && std::ptr::eq(node, root) && !Self::bbox_hits(vu, &node.bbox(), &mtip, &mtail, true) {
            // (lane S30: the character's own box, CBBox::GetIntersect -- missed, the node is left whole)
            if !identity {
                self.stack.pop();
            }
            self.chain.pop();
            return;
        }
        if !skip && !node.dis.is_empty() {
            // the world's nodes stop at their first hit and skip back faces (CDIVector's defaults)
            Self::load_tip_tail(vu, &mtail, &mtip, 32);
            let mut done = false;
            for (i, d) in node.dis.iter().enumerate() {
                if done {
                    break;
                }
                let flags = u32::from_le_bytes(d.head[8..12].try_into().unwrap());
                if flags & 2 == 0 || !self.poly_collides(flags) {
                    continue;
                }
                let ptcount = (flags >> 2) & 0xFF;
                if ptcount != 0 {
                    Self::load_plane(vu, &d.points);
                }
                if s.hits.len() < s.buf
                    && let Some((is, norm)) = Self::di_hit(vu, node, d, flags, &mtail, &mtip)
                {
                    done = true;
                    let (pos, nrm) = Self::to_world(vu, self.top(), is, norm);
                    let mtw = self.mtw();
                    s.hits.push(Hit {
                        pos,
                        norm: nrm,
                        flags,
                        index: i,
                        node: node.name.clone(),
                        node_ptr: node,
                        mtw,
                        points: d.points.clone(),
                    });
                }
            }
        }
        if !skip {
            for c in &node.children {
                self.node_get(vu, c, root, s, ignore);
            }
        }
        if !identity {
            self.stack.pop();
        }
        self.chain.pop();
    }

    /// The cells' walk shared by `GetIntersect` and `GetAltitude`.
    fn walk_single(&mut self, vu: &mut vu::Vu1, s: &mut Set, ignore: *const Node) {
        self.stack = vec![m::IDENTITY];
        self.char_seen.clear();
        for (c, a) in self.walk() {
            if (self.own == Some(a) || self.stand_ins.contains(&a)) && a != c {
                continue;
            }
            let root = &self.world.tree.children[a];
            if a == c {
                self.in_world = false;
                for (pn, pm) in self.cell_props(c) {
                    if !is_identity(&pm) {
                        self.push_mul(&pm);
                        self.node_get(vu, pn, pn, s, ignore);
                        self.stack.pop();
                    } else {
                        self.node_get(vu, pn, pn, s, ignore);
                    }
                }
            }
            self.in_world = true;
            self.node_get(vu, root, root, s, ignore);
            if a == c {
                self.walk_chars(c, &mut |me, n| me.node_get(vu, n, n, s, ignore));
            }
        }
    }

    /// Lane S30: the characters in a cell, after its own node (each once a walk: `seen` by index).
    fn walk_chars(&mut self, c: usize, f: &mut dyn FnMut(&mut Self, &Node)) {
        let g = &self.world.cells;
        let (x, z) = ((c as i32) % g.cx, (c as i32) / g.cx);
        let chars = std::mem::take(&mut self.chars);
        for (k, ch) in chars.iter().enumerate() {
            let b = ch.cells;
            if x < b[0] || x > b[1] || z < b[2] || z > b[3] || ch.node.flags() & F_ACTIVE == 0 || !self.char_seen.insert(k) {
                continue;
            }
            self.in_world = true;
            f(self, &ch.node);
        }
        self.chars = chars;
    }

    /// `CGrid::GetIntersect`: the ray's hits, in the walk's order.
    pub fn intersect(&mut self, vu0: &mut Vu0, s: &mut Set, ignore: *const Node) {
        self.intersect_inner(vu0, s, ignore);
        self.ladder_hits += s.hits.iter().filter(|h| h.appflags() == 2).count();
    }

    fn intersect_inner(&mut self, vu0: &mut Vu0, s: &mut Set, ignore: *const Node) {
        s.hits.clear();
        self.set_boundary(&[s.tail, s.tip], true);
        self.walk_single(vu0.vu(), s, ignore);
    }

    /// `CGrid::GetAltitude`: the vertical through the tail, 50000 up and down.
    pub fn altitude(&mut self, vu0: &mut Vu0, s: &mut Set, ignore: *const Node) {
        self.altitude_inner(vu0, s, ignore);
        self.ladder_hits += s.hits.iter().filter(|h| h.appflags() == 2).count();
    }

    fn altitude_inner(&mut self, vu0: &mut Vu0, s: &mut Set, ignore: *const Node) {
        s.hits.clear();
        s.tail = [s.tail[0], 50000.0, s.tail[2]];
        s.tip = [s.tail[0], -50000.0, s.tail[2]];
        self.set_boundary(&[s.tail], false);
        self.walk_single(vu0.vu(), s, ignore);
    }

    /// Lane S26: `CGrid::GetIntersectBatch` for one proximity set (type 4: the sphere at the tail,
    /// its radius in the tip's x) over the mission's characters, `chars` -- the world's own nodes
    /// carry no node extension, and a set with bit 19 (the blast's: `m_socom2_bit19`) counts only
    /// nodes with one; a set without it is refused (`Refused::Sphere`). The walk is the batch's: the
    /// cells of the square the radius spans (cell_out passes every cell of a two-point non-line
    /// boundary), rows of z then x, each cell's atoms in its list's order -- a character's atoms
    /// first (Update links a node in after the cell's own: the last moved first, `chars`' order) --
    /// each node once; a character is a hit when its box's centre lies in the cube of the radius
    /// about the tail taken into its frame (`InCube` under `Vu0MatrixInverseWithUniformScale` of
    /// its matrix), its subtree done either way. The hit's point and normal are never written by the
    /// game (the port prints the buffer's leftovers): only the node is answered.
    pub fn proximity(&mut self, s: &mut Set, chars: &[Character]) {
        s.hits.clear();
        if s.ty() != 4 || s.word0 >> 19 & 1 == 0 {
            self.refused.get_or_insert(Refused::Sphere);
            return;
        }
        let r = s.tip[0];
        let t = s.tail;
        let min = |a: f32, b: f32| if a < b { a } else { b };
        let max = |a: f32, b: f32| if a > b { a } else { b };
        let (lx, lz) = (min(t[0], t[0] - r), min(t[2], t[2] - r));
        let (hx, hz) = (max(t[0], t[0] + r), max(t[2], t[2] + r));
        self.set_extents(&[[lx, 0.0, lz], [hx, 0.0, hz]], false);
        let (ix, iz, ixb, izb) = (self.t.ix, self.t.iz, self.t.ixb, self.t.izb);
        let cells: Vec<[i32; 4]> = chars.iter().map(|c| self.char_cells(c)).collect();
        let mut seen = vec![false; chars.len()];
        for z in iz..izb {
            for x in ix..ixb {
                for (k, c) in chars.iter().enumerate() {
                    let b = cells[k];
                    if seen[k] || !c.active || x < b[0] || x > b[1] || z < b[2] || z > b[3] {
                        continue;
                    }
                    seen[k] = true;
                    let inv = m::inverse_uniform_scale(&c.m);
                    let p = m::transform3(&inv, &t);
                    let ctr: [f32; 3] = std::array::from_fn(|i| c.min[i] + (c.max[i] - c.min[i]) * 0.5);
                    let inside = (0..3).all(|i| p[i] + r >= ctr[i] && p[i] - r <= ctr[i]);
                    if inside && s.hits.len() < s.buf {
                        s.hits.push(Hit {
                            pos: [0.0; 3],
                            norm: [0.0; 3],
                            flags: 0,
                            index: usize::MAX,
                            node: c.name.clone(),
                            node_ptr: std::ptr::null(),
                            mtw: Some(c.m),
                            points: vec![],
                        });
                    }
                }
            }
        }
    }

    /// `gridAddNodeToGrids`' cells for a character: its box's corners through its matrix, boxed
    /// again, each side pulled in by a ten-thousandth of the box's size -- [x0, x1, z0, z1].
    fn char_cells(&self, c: &Character) -> [i32; 4] {
        let g = &self.world.cells;
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for k in 0..8 {
            let v = [
                if k & 1 == 0 { c.min[0] } else { c.max[0] },
                if k & 2 == 0 { c.min[1] } else { c.max[1] },
                if k & 4 == 0 { c.min[2] } else { c.max[2] },
            ];
            let w: [f32; 3] = std::array::from_fn(|i| c.m[i] * v[0] + c.m[4 + i] * v[1] + c.m[8 + i] * v[2] + c.m[12 + i]);
            for i in 0..3 {
                lo[i] = lo[i].min(w[i]);
                hi[i] = hi[i].max(w[i]);
            }
        }
        let tx = 0.0001f32 * (hi[0] - lo[0]);
        let tz = 0.0001f32 * (hi[2] - lo[2]);
        let idx = |d: f32, v: f32, o: f32, n: i32| ((g.inv * (d + (v - o))) as i32).max(0).min(n - 1);
        [
            idx(tx, lo[0], g.origin[0], g.cx),
            idx(-tx, hi[0], g.origin[0], g.cx),
            idx(tz, lo[2], g.origin[2], g.cy),
            idx(-tz, hi[2], g.origin[2], g.cy),
        ]
    }

    /// `CGrid::GetIntersectBatch`: every set's hits from one walk of the cells any of them marks
    /// (`BatchMarked` is the cell's marks and-ed with a nonzero constant: every set is searched in
    /// every marked cell), each node once a walk.
    pub fn batch(&mut self, vu0: &mut Vu0, sets: &mut [Set], ignore: &[*const Node]) {
        self.batch_inner(vu0, sets, ignore);
        self.ladder_hits += sets.iter().flat_map(|s| s.hits.iter()).filter(|h| h.appflags() == 2).count();
    }

    fn batch_inner(&mut self, vu0: &mut Vu0, sets: &mut [Set], ignore: &[*const Node]) {
        let n = sets.len();
        if n == 0 {
            return;
        }
        let vu = vu0.vu();
        let mut lo = [sets[0].tail[0], sets[0].tail[2]];
        let mut hi = lo;
        for s in sets.iter_mut() {
            s.hits.clear();
            let mut take = |p: [f32; 3]| {
                lo[0] = if lo[0] < p[0] { lo[0] } else { p[0] };
                lo[1] = if lo[1] < p[2] { lo[1] } else { p[2] };
                hi[0] = if hi[0] > p[0] { hi[0] } else { p[0] };
                hi[1] = if hi[1] > p[2] { hi[1] } else { p[2] };
            };
            match s.ty() {
                2 => {
                    take(s.tail);
                    take(s.tip);
                }
                1 => take(s.tail),
                _ => {
                    self.refused.get_or_insert(Refused::Sphere);
                    return;
                }
            }
        }
        let ext = [[lo[0], 0.0, lo[1]], [hi[0], 0.0, hi[1]]];
        self.set_extents(&ext, false);
        let (ix, iz, ixb, izb) = (self.t.ix, self.t.iz, self.t.ixb, self.t.izb);
        let w = ixb - ix;
        let mut marks = vec![0u32; (w * (izb - iz)) as usize];
        for (i, s) in sets.iter().enumerate() {
            match s.ty() {
                2 => self.set_boundary(&[s.tail, s.tip], true),
                _ => self.set_boundary(&[[s.tail[0], 0.0, s.tail[2]]], false),
            }
            self.t.xx = self.t.ix;
            self.t.zz = self.t.iz - 1;
            while self.next_index() {
                let (x, z) = (self.t.xx, self.t.zz);
                if !self.cell_out(x, z) {
                    // a set outside the batch's box (a NaN place: MIN/MAX drop it from the box but its
                    // own walk still marks cell 0) writes outside CellCheck in the game -- memory this
                    // walk never reads: counted, not kept
                    let k = (x - ix) as i64 + w as i64 * (z - iz) as i64;
                    match marks.get_mut(k as usize).filter(|_| k >= 0) {
                        Some(mk) => *mk |= 1 << (i % 32),
                        None => self.stray_marks += 1,
                    }
                }
            }
        }
        self.set_extents(&ext, false);
        self.stack = vec![m::IDENTITY];
        self.char_seen.clear();
        let mut seen = HashSet::new();
        let mut done: Vec<Option<*const Node>> = vec![None; n];
        for z in iz..izb {
            for x in ix..ixb {
                if marks[((x - ix) + w * (z - iz)) as usize] == 0 {
                    continue;
                }
                let c = self.cell_at(x, z);
                let list: Vec<usize> = self.atoms(c).collect();
                for a in list {
                    if (self.own == Some(a) || self.stand_ins.contains(&a)) && a != c {
                        continue;
                    }
                    let ent = &self.world.tree.children[a];
                    if ent.flags() & F_ACTIVE == 0 || !seen.insert(a) {
                        continue;
                    }
                    done.iter_mut().for_each(|d| *d = None);
                    if a == c {
                        self.in_world = false;
                        for (pn, pm) in self.cell_props(c) {
                            if !is_identity(&pm) {
                                self.push_mul(&pm);
                                self.node_batch(vu, pn, pn, sets, ignore, &mut done);
                                self.stack.pop();
                            } else {
                                self.node_batch(vu, pn, pn, sets, ignore, &mut done);
                            }
                        }
                    }
                    self.in_world = true;
                    self.node_batch(vu, ent, ent, sets, ignore, &mut done);
                    if a == c {
                        // (lane S30: the characters linked in after the cell's own node)
                        self.walk_chars(c, &mut |me, n| {
                            done.iter_mut().for_each(|d| *d = None);
                            me.node_batch(vu, n, n, sets, ignore, &mut done)
                        });
                    }
                }
            }
        }
    }

    /// `CGrid::NodeGetIntersectBatch`: `done[i]` the node set i's search stopped at.
    fn node_batch<'n>(
        &mut self,
        vu: &mut vu::Vu1,
        node: &'n Node,
        root: &'n Node,
        sets: &mut [Set],
        ignore: &[*const Node],
        done: &mut [Option<*const Node>],
    ) {
        if node.flags() & F_ACTIVE == 0 || node.flags() & F_HAS_DI == 0 {
            return;
        }
        let n = sets.len();
        let me: *const Node = node;
        let mut skip = true;
        for i in 0..n {
            // TestMask(1 << m_region_shift), a zero bit counting as the first
            let bit = 1u32 << ((node.flags() >> 13) & 31);
            let bit = if bit == 0 { 1 } else { bit };
            if ignore.get(i).is_some_and(|p| std::ptr::eq(*p, node)) || sets[i].mask & bit == 0 {
                done[i] = Some(me);
            }
            if skip && done[i].is_none() {
                skip = false;
            }
        }
        if !skip {
            let mx = node.matrix();
            self.chain.push(mx);
            let identity = is_identity(&mx);
            if !identity {
                self.push_mul(&mx);
            }
            let inv = m::inverse_uniform_scale(self.top());
            for j in 0..n {
                if done[j].is_some() {
                    continue;
                }
                let s = &mut sets[j];
                let (mtail, mtip) = match s.ty() {
                    2 => {
                        if root.character && !s.ray_chars() {
                            done[j] = Some(me);
                            continue;
                        }
                        (m::transform3(&inv, &s.tail), m::transform3(&inv, &s.tip))
                    }
                    _ => {
                        if root.character && !s.alt_chars() {
                            done[j] = Some(me);
                            continue;
                        }
                        let top = [s.tail[0], 50000.0, s.tail[2]];
                        let bot = [s.tail[0], -50000.0, s.tail[2]];
                        (m::transform3(&inv, &top), m::transform3(&inv, &bot))
                    }
                };
                if seg_misses(node, &mtip, &mtail) {
                    done[j] = Some(me);
                } else if root.character && std::ptr::eq(node, root) && !Self::bbox_hits(vu, &node.bbox(), &mtip, &mtail, true) {
                    // (lane S30: the character's own box, CBBox::GetIntersect)
                    done[j] = Some(me);
                }
                if done[j].is_some() {
                    continue;
                }
                Self::load_tip_tail(vu, &mtail, &mtip, 32);
                let ty = s.ty();
                let mut hit = false;
                for (i, d) in node.dis.iter().enumerate() {
                    if hit {
                        break;
                    }
                    let flags = u32::from_le_bytes(d.head[8..12].try_into().unwrap());
                    if !self.poly_collides(flags) {
                        continue;
                    }
                    let ptcount = (flags >> 2) & 0xFF;
                    if ptcount != 0 {
                        Self::load_plane(vu, &d.points);
                    }
                    let want = if ty == 2 { 2 } else { 1 };
                    if flags & want != 0
                        && s.hits.len() < s.buf
                        && let Some((is, norm)) = Self::di_hit(vu, node, d, flags, &mtail, &mtip)
                    {
                        hit = true;
                        let (pos, nrm) = Self::to_world(vu, self.top(), is, norm);
                        let mtw = self.mtw();
                    s.hits.push(Hit {
                        pos,
                        norm: nrm,
                        flags,
                        index: i,
                        node: node.name.clone(),
                        node_ptr: node,
                        mtw,
                        points: d.points.clone(),
                    });
                    }
                }
            }
            for c in &node.children {
                self.node_batch(vu, c, root, sets, ignore, done);
            }
            if !identity {
                self.stack.pop();
            }
            self.chain.pop();
        }
        for d in done.iter_mut() {
            if *d == Some(me) {
                *d = None;
            }
        }
    }
}


/// One `[di]` line of the port's record (socom-port `PLAT_DI_TRACE=1`): the query's kind (`I` a
/// ray, `A` an altitude, `B` a batch set), the set as it was asked, the port's hits, the camera's
/// collision flag (`None`: a record from before the flag was traced).
#[derive(Clone, Debug)]
pub struct DiLine {
    pub kind: u8,
    pub set: Set,
    pub hits: Vec<Hit>,
    pub cam: Option<bool>,
}

/// A `[di]` line. `old`: the first records' form (the type and the ray's character bit in place of
/// the first word and the buffer count -- 256 taken).
pub fn parse_di(line: &str, old: bool) -> Option<DiLine> {
    let r = line.strip_prefix("[di] ")?;
    let t: Vec<&str> = r.split(' ').collect();
    // %a prints a NaN or an infinity by name (an AI's lost place: Road4's tail in fix-move1)
    let hx = |i: usize| {
        let w = *t.get(i)?;
        match w.trim_start_matches('-') {
            "nan" => Some(if w.starts_with('-') { -f32::NAN } else { f32::NAN }),
            "inf" => Some(if w.starts_with('-') { f32::NEG_INFINITY } else { f32::INFINITY }),
            _ => crate::record::hexf(w),
        }
    };
    let f3 = |i: usize| Some([hx(i)?, hx(i + 1)?, hx(i + 2)?]);
    let (word0, buf) = if old {
        let ty: u32 = t.get(1)?.parse().ok()?;
        let ch: u32 = t.get(2)?.parse().ok()?;
        (ty | ch << 16 | ch << 17, 256)
    } else {
        (u32::from_str_radix(t.get(1)?, 16).ok()?, t.get(2)?.parse().ok()?)
    };
    let ignore = (*t.get(3)? != "-").then(|| t[3].as_bytes().to_vec());
    let tail = f3(5)?;
    let tip = f3(9)?;
    let mask = u32::from_str_radix(t.get(13)?, 16).ok()?;
    let n: usize = t.get(15)?.parse().ok()?;
    let mut hits = vec![];
    let mut i = 16;
    for _ in 0..n {
        if *t.get(i)? != "h" {
            return None;
        }
        let flags = if *t.get(i + 7)? == "-" { 0 } else { u32::from_str_radix(t[i + 7], 16).ok()? };
        hits.push(Hit {
            pos: f3(i + 1)?,
            norm: f3(i + 4)?,
            flags,
            index: t.get(i + 8)?.parse::<i64>().ok()? as usize,
            node: t.get(i + 9)?.as_bytes().to_vec(),
            node_ptr: std::ptr::null(),
            mtw: None,
            points: vec![],
        });
        i += 10;
    }
    let cam = (t.get(i) == Some(&"cam")).then(|| t.get(i + 1) == Some(&"1"));
    Some(DiLine {
        kind: t.first()?.as_bytes()[0],
        set: Set { word0, tail, tip, buf, mask, ignore, hits: vec![] },
        hits,
        cam,
    })
}

/// (lane n50) The control: SEALs' world children walked as world atoms too, as before.
fn seal_atoms() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("N64_SEAL_ATOMS").is_some())
}
