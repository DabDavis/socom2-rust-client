//! The world's grid as LoadWorld leaves it (znode/grid_main.cpp, grid_cell.cpp,
//! grid_clutter.cpp): each cell's atom list -- the world's nodes that overlap it, linked
//! after the cell's own atom, the newest first (`gridAddNodeToGrids`) -- and its two clutter
//! lists (`CGrid::ReadClutter`, `CGrid::AddClutter`, `CCell::AddClutter`,
//! `CClutterList::Add`), with the props they hold. Held to oracle op 18.
//!
//! **The insertion order.** `CWorld::AddChild` inserts each child as it is added (the light
//! list's, then the world tree's), `DismemberWorldModel` the world model's children after; a
//! landmark (`AddLandmark`: `RemoveFromParent`) leaves the grid. So a cell's list is the world's
//! remaining non-cell children that overlap it, last child first.
//!
//! **Refused** (`None`): a world child that borrows its parent's box while it is inserted (its
//! parent is not yet the world: `GetBBox` reads the old one, none), a clutter prop with no
//! `params` key (its fades are `new`'s memory), a model whose box is its parent's, a prop held
//! by fifteen cells (`AddHolder` refuses the sixteenth: the prop is deleted while the earlier
//! cells' lists still point at it).

use crate::node::{F_HAS_DI, Node};
use crate::zar::{Fetched, Key, Zar};

const F_REFLECTIVE: u32 = 1 << 10;
const F_PARENT_BBOX: u32 = 1 << 30;

/// A clutter prop (`CClutter`, 0x70 bytes): what `Read` fetched (`params`' 0x60 bytes over
/// the constructor's, the holder count cleared) and its inverse scale, its model.
#[derive(Clone, Debug, PartialEq)]
pub struct Clutter {
    /// 0x00-0x60: the matrix (or the rotation form's two rotations, translation and scale), the
    /// fades, the flag word (0x4C), the fade in, the colour (0x5C); then `scale_inverse`.
    pub raw: [u8; 0x64],
    /// The model's (library, model), `None` for "NULL" or a name no library has.
    pub model: Option<(usize, usize)>,
    /// `m_count`: the cells' lists holding it.
    pub count: u32,
}

impl Clutter {
    pub fn f(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.raw[at..at + 4].try_into().unwrap())
    }
    pub fn word(&self) -> u32 {
        u32::from_le_bytes(self.raw[0x4C..0x50].try_into().unwrap())
    }
    /// `m_bit0`: faded out with distance.
    pub fn fades_out(&self) -> bool {
        self.word() & 1 != 0
    }
    /// `m_quat`: the rotation form.
    pub fn quat(&self) -> bool {
        self.word() & 2 != 0
    }
    pub fn far_fade_sq(&self) -> f32 {
        self.f(0x44)
    }
    pub fn scale_inverse(&self) -> f32 {
        self.f(0x60)
    }
    /// `GetTranslate`: the matrix's last row, or the rotation form's third.
    pub fn translate(&self) -> [f32; 3] {
        let r = if self.quat() { 0x20 } else { 0x30 };
        [self.f(r), self.f(r + 4), self.f(r + 8)]
    }
}

/// A `CClutterList`: its flags and props (indices into [`Grid::clutter`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClutterList {
    /// `m_ContainsRepelClutter`.
    pub repel: bool,
    /// `m_max_farFadeSq`.
    pub max_far: f32,
    /// `m_socom2_14`: the props put in front (not reflective).
    pub front: i32,
    pub items: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// The world's children linked after the cell's own atom, in list order (indices into
    /// the world's children).
    pub atoms: Vec<usize>,
    /// `m_clutterList`, `m_clutterListDI`.
    pub lists: [ClutterList; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub origin: [f32; 3],
    pub dim: f32,
    pub cx: i32,
    pub cy: i32,
    pub inv: f32,
    /// `m_GridCellTol`, `m_ClutterTol`.
    pub cell_tol: f32,
    pub clutter_tol: f32,
    /// The cells by index (x + z * cx): the world's first children.
    pub cells: Vec<Cell>,
    pub clutter: Vec<Clutter>,
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// `CMatrix::Transform(const CPnt3D *, CPnt3D *, n)` for one point.
fn transform3(m: &[f32; 16], v: &[f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let mut acc = m[k] * v[0];
        acc += m[4 + k] * v[1];
        acc += m[8 + k] * v[2];
        acc + m[12 + k] * 1.0
    })
}

/// `GridCellIndex`: a coordinate's cell, a ten-thousandth in, held inside the grid.
fn cell_index(v: f32, o: f32, inv: f32, n: i32) -> i32 {
    ((inv * (0.0001 + (v - o))) as i32).max(0).min(n - 1)
}

impl Grid {
    /// `CGrid::Create`: the cells laid out, none holding anything yet.
    pub fn new(origin: [f32; 3], dim: f32, cx: i32, cy: i32) -> Grid {
        let n = (cx.max(0) * cy.max(0)) as usize;
        Grid {
            origin,
            dim,
            cx,
            cy,
            inv: 1.0 / dim,
            cell_tol: 0.5 * (2.0 * (dim * dim)).sqrt(),
            clutter_tol: 0.0,
            cells: vec![Cell::default(); n],
            clutter: vec![],
        }
    }

    fn slot(&self, x: i32, z: i32) -> usize {
        let x = x.max(0).min(self.cx - 1);
        let z = z.max(0).min(self.cy - 1);
        (x + z * self.cx) as usize
    }

    /// `gridAddNodeToGrids(node)` (never a cell): the node's box through its matrix, the cells
    /// it overlaps (each side a ten-thousandth of the box in), the node linked first in each.
    /// `bbox` is what `GetBBox` answers.
    pub fn insert(&mut self, child: usize, matrix: &[f32; 16], bbox: &[f32; 6]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for i in 0..8 {
            let p = [
                bbox[if i & 1 != 0 { 3 } else { 0 }],
                bbox[if i & 2 != 0 { 4 } else { 1 }],
                bbox[if i & 4 != 0 { 5 } else { 2 }],
            ];
            let q = transform3(matrix, &p);
            for k in 0..3 {
                // func_002A9550: the box of the points, a compare at a time
                if i == 0 || q[k] < lo[k] {
                    lo[k] = q[k];
                }
                if i == 0 || q[k] > hi[k] {
                    hi[k] = q[k];
                }
            }
        }
        let tx = 0.0001 * (hi[0] - lo[0]);
        let tz = 0.0001 * (hi[2] - lo[2]);
        let x0 = ((self.inv * (tx + (lo[0] - self.origin[0]))) as i32).max(0).min(self.cx - 1);
        let z0 = ((self.inv * (tz + (lo[2] - self.origin[2]))) as i32).max(0).min(self.cy - 1);
        let x1 = ((self.inv * (-tx + (hi[0] - self.origin[0]))) as i32).max(0).min(self.cx - 1);
        let z1 = ((self.inv * (-tz + (hi[2] - self.origin[2]))) as i32).max(0).min(self.cy - 1);
        for x in x0..=x1 {
            for z in z0..=z1 {
                let s = self.slot(x, z);
                self.cells[s].atoms.insert(0, child);
            }
        }
    }

    /// `gridRemoveNodeFromGrids(node)`: its atoms unlinked.
    pub fn remove(&mut self, child: usize) {
        for c in self.cells.iter_mut() {
            c.atoms.retain(|&a| a != child);
        }
    }

    /// `CGrid::ReadClutter`'s props out of the map's `clutter.zar` (version 4): each model
    /// key's props, each read (`CClutter::Read`) and handed to the cells (`CGrid::AddClutter`).
    /// `model(name)` finds a model ((library, model), its tree to read and mark).
    pub fn read_clutter(&mut self, z: &Zar, root: &Key, mut model: impl FnMut(&[u8]) -> Option<((usize, usize), *mut Node)>) -> Option<()> {
        for k in &root.children {
            let name = k.name.as_deref().unwrap_or_default();
            let m = if name == b"NULL" { None } else { model(name) };
            for j in &k.children {
                // CClutter::Read: the node made dynamic (done where the model is marked), the
                // params, the count cleared, the inverse scale (its fetch the answer)
                let mut raw = [0u8; 0x64];
                match j.find(b"params").map(|p| z.fetch_size(p, 0x60)) {
                    Some(Fetched::Read(b)) => raw[..0x60].copy_from_slice(b),
                    _ => return None,
                }
                let w = u32::from_le_bytes(raw[0x4C..0x50].try_into().unwrap()) & !(0xF << 14);
                raw[0x4C..0x50].copy_from_slice(&w.to_le_bytes());
                let ok = match j.find(b"scale_inverse").map(|p| z.fetch_size(p, 4)) {
                    Some(Fetched::Read(b)) => {
                        raw[0x60..].copy_from_slice(b);
                        true
                    }
                    Some(Fetched::Unread) => true,
                    _ => false,
                };
                if !ok {
                    continue;
                }
                let Some((lm, node)) = m else {
                    continue; // AddClutter: no node
                };
                let c = Clutter {
                    raw,
                    model: Some(lm),
                    count: 0,
                };
                // SAFETY: the caller hands a pointer to the model's tree, alive for the call
                let node = unsafe { &mut *node };
                self.add_clutter(c, node)?;
            }
        }
        Some(())
    }

    /// `CGrid::AddClutter`: the prop to every cell its box (the model's, unscaled by the
    /// inverse scale, moved by the translation) covers, x by x and z by z.
    fn add_clutter(&mut self, c: Clutter, node: &mut Node) -> Option<()> {
        if node.flags() & F_PARENT_BBOX != 0 {
            return None;
        }
        let bb = node.bbox();
        let s = c.scale_inverse();
        let t = c.translate();
        let k = 1.0 / s;
        let lo = [bb[0] * k + t[0], bb[1] * k + t[1], bb[2] * k + t[2]];
        let hi = [bb[3] * k + t[0], bb[4] * k + t[1], bb[5] * k + t[2]];
        // CFRect(lo, hi) -> SetTraversalBoundary: the two corners' cells, the box between
        let (ax, bx) = (
            cell_index(lo[0], self.origin[0], self.inv, self.cx),
            cell_index(hi[0], self.origin[0], self.inv, self.cx),
        );
        let (az, bz) = (
            cell_index(lo[2], self.origin[2], self.inv, self.cy),
            cell_index(hi[2], self.origin[2], self.inv, self.cy),
        );
        let id = self.clutter.len();
        self.clutter.push(c);
        // CCell::AddClutter: the DI set up first when the node has none
        if node.flags() & F_HAS_DI == 0 {
            set_descendant_di(node);
        }
        let di = node.flags() & F_HAS_DI != 0;
        let reflective = node.flags() & F_REFLECTIVE != 0;
        for x in ax.min(bx)..=ax.max(bx) {
            for z in az.min(bz)..=az.max(bz) {
                let s = self.slot(x, z);
                if self.clutter[id].count >= 15 {
                    return None;
                }
                self.clutter[id].count += 1;
                let (fades, far, quat) = (
                    self.clutter[id].fades_out(),
                    self.clutter[id].far_fade_sq(),
                    self.clutter[id].quat(),
                );
                let clutter = &self.clutter;
                let list = &mut self.cells[s].lists[di as usize];
                list_add(list, clutter, id, fades, far, quat, reflective);
            }
        }
        Some(())
    }
}

/// `CClutterList::Add` past the holder test (`AddHolder` counted by the caller).
fn list_add(l: &mut ClutterList, all: &[Clutter], id: usize, fades: bool, far: f32, quat: bool, reflective: bool) {
    if l.items.is_empty() {
        l.repel = false;
        l.max_far = 0.0;
    }
    if quat {
        l.repel = true;
    }
    if fades && far > l.max_far {
        l.max_far = far;
    }
    if reflective {
        l.items.push(id);
    } else {
        l.items.insert(l.front as usize, id);
        l.front += 1;
    }
    if l.items.len() > 1 {
        for i in (0..l.items.len() - 1).rev() {
            let p = &all[l.items[i]];
            if p.fades_out() {
                if !fades || far > p.far_fade_sq() {
                    l.items.swap(i, i + 1);
                } else {
                    return;
                }
            }
        }
    }
}

/// `CNode::SetDescendantDI(true)`: whether the node or anything below it has DIs, marked on
/// each on the way back up.
pub fn set_descendant_di(n: &mut Node) -> bool {
    let mut any = false;
    for c in n.children.iter_mut() {
        any |= set_descendant_di(c);
    }
    let has = !n.dis.is_empty() || any;
    let f = n.flags();
    n.set_flags(if has { f | F_HAS_DI } else { f & !F_HAS_DI });
    has
}

/// The world's box (`GetBBox` of a node), as [`Grid::insert`] takes it.
pub fn bbox_of(params: &[u8]) -> [f32; 6] {
    std::array::from_fn(|i| f32_at(params, 0x40 + 4 * i))
}
