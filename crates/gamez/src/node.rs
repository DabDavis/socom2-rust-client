//! A model's scene graph off a `_GEO.ZED`: `CModel::Create` / `CModel::Read`,
//! `CNode::Read` (both forms), `ReadDataBegin`, `ReadChildren`, `CreateInstance`
//! and `CLight::Read` (znode/node_io.cpp), `CVisual::Create` and the visuals'
//! `Read`s (vis_main.cpp, vis_mesh.cpp), `CDI::Create` / `CDI::Read`
//! (int_main.cpp), and what `AddVisual`, `AddDI` and `AddChild` turn on
//! (node_main.cpp).
//!
//! A model key holds `nparams` (the 0x60-byte tag_NODE_PARAMS: a matrix, a box,
//! the type at 0x58, a word of flags at 0x5C), `regionmask`, and `visuals`, `di`
//! and `children` lists. A child without a `NodeType` key (every one on the
//! disc) is made by its params' type: 2 an instance of the model its
//! `model_name` names, 1 or 5 a node, 8 a light (which reads no children and
//! makes its box from its ranges), 9 a lens flare; any other type is dropped,
//! its subtree with it. A child with `NodeType` is a plain node whose `matrix`
//! and `bbox` keys are read over the defaults.
//!
//! The reads turn bits of word 0x5C on: transparent (7) for a visual whose flags
//! have bit 0 and not bit 8, has-DI (12) for a DI, has-visuals (23) for a visual
//! here or below, has-mesh (24) for a visual of type 1.
//!
//! Refused (`None`), where the game would read what was never written: a node
//! whose `nparams` is missing or short (InitNodeParams leaves the box as the
//! stack held it), a model whose own key has `matrix` or `bbox` (the top read's
//! form then depends on `CSaveLoad::m_version`, never initialised), a DI whose
//! `params` or `points` key is shorter than the read.

use crate::zar::{Fetched, Key, Zar};
use std::cell::RefCell;
use std::rc::Rc;

pub const PARAMS: usize = 0x60;

pub const TYPE_INSTANCE: u16 = 2;
pub const TYPE_LIGHT: u16 = 8;
pub const TYPE_LENS_FLARE: u16 = 9;

pub const F_ACTIVE: u32 = 1;
pub const F_DYNAMIC_MOTION: u32 = 1 << 1;
pub const F_DYNAMIC_LIGHT: u32 = 1 << 2;
pub const F_LANDMARK: u32 = 1 << 3;
pub const F_TRANSPARENT: u32 = 1 << 7;
pub const F_BUMPMAP: u32 = 1 << 11;
pub const F_HAS_DI: u32 = 1 << 12;
pub const F_SHADOW: u32 = 1 << 19;
pub const F_CHAR_COMMON: u32 = 1 << 21;
pub const F_HAS_VISUALS: u32 = 1 << 23;
pub const F_HAS_MESH: u32 = 1 << 24;
pub const F_CLUTTER: u32 = 1 << 28;

#[derive(Clone, Debug, PartialEq)]
pub struct Visual {
    /// `m_type`: -1 or 0 a plain visual, 1 a mesh, 2 a sub-mesh (vparams' byte 4 when read).
    pub ty: i8,
    /// What `vtype` made it: -1, 0, 1, 2.
    pub vtype: i32,
    /// tag_VISUAL_HEAD's flags word.
    pub flags: u32,
    /// The `vparams` record, when it was read.
    pub vparams: Option<[u8; 0x18]>,
    /// A sub-mesh's `matrix_id` (0xABCD when it has none).
    pub matrix_id: Option<u32>,
    /// The visual's key name.
    pub key: Vec<u8>,
    /// `m_lodMesh`: each view's buffer head, as its position in the `_MDL.ZED`'s
    /// data ([`crate::vis::Mdl`]), or none (set by the hookup).
    pub views: Vec<Option<usize>>,
    /// The archive the views are in ([`crate::vis::Mdl::id`]), once a hookup set one.
    pub mdl: Option<usize>,
    /// `m_dynTexList`'s texture handles as the hookup's selects listed them (ids, each
    /// once; the detail layers' are not modelled).
    pub textures: Vec<u32>,
    /// The detail layers `CVisual::Read` read (`detail_cnt`, `detail_size`, `detail_buff`).
    pub details: Details,
    /// Once the first `SetBuffer` resolved the layers' names: each entry's texture, in
    /// order (none: not even the null texture).
    pub detail_tex: Vec<Option<u32>>,
}

/// A visual's detail layers as `CVisual::Read` leaves them: `detail_cnt` layers of 0x10
/// bytes (`tag_DETAIL_PARAMS`: f32 range squared, u16 entries, u16 resolved, u16 the
/// chain's quadwords to it, u16 its own, the entries' pointer) and their entries after
/// them, 12 bytes each (the texture -- a name's offset in the block until the first
/// `SetBuffer` resolves it --, u16 a select halfword, f32).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Details {
    /// `detail_cnt` 0 or missing.
    #[default]
    None,
    /// `detail_size` bytes of `detail_buff`.
    Read { count: u32, block: Vec<u8> },
    /// The count without its size or its whole block: the game left malloc's memory.
    Unread,
}

/// A visual as nodes hold it: shared. `CNode::_Copy` gives a copy the same plain
/// visuals (`AddVisual` counting a reference), so a view a hookup adds to a model's
/// visual is its instances' too; the holders are the `Rc`'s strong count, which is
/// what `CVisual::Release` counts down.
pub type VisRef = Rc<RefCell<Visual>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Di {
    /// tag_DI_HEAD as read, a type of 0 made 3 (a polygon).
    pub head: [u8; 12],
    pub points: Vec<[f32; 4]>,
}

impl Di {
    pub fn ditype(&self) -> u32 {
        u32::from_le_bytes(self.head[8..12].try_into().unwrap()) & 3
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Model,
    Node,
    Light,
    LensFlare,
    /// An instance of the named model.
    Instance,
    /// The world (type 6).
    World,
    /// A grid cell (type 10).
    Cell,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub name: Vec<u8>,
    pub params: [u8; PARAMS],
    pub region_mask: u32,
    /// An instance's model.
    pub model_name: Option<Vec<u8>>,
    pub visuals: Vec<VisRef>,
    pub dis: Vec<Di>,
    pub children: Vec<Node>,
    /// `m_vid`: the view this node draws (the hookup sets an instance's).
    pub vid: i16,
    /// A mesh model's hookup (`hookupMesh`).
    pub mesh: Option<crate::vis::MeshHook>,
    /// `m_model`: the model an instance is of, by its name (the model's own spelling).
    pub model: Option<Vec<u8>>,
    /// An instance's place in the order `CNode::CreateInstance` made them (its
    /// model's `m_list` holds these), so the hookups can find it again.
    pub serial: Option<u32>,
    /// `m_socom2_a1`'s bit 2: an instance of a common-character model, or a node the
    /// world made one (`CopyParams` gives its copies a bump map for it).
    pub character: bool,
    /// Added somewhere with `m_shadow` set: `AddChild` made it a shadow caster
    /// (`UpdateShadowCasters` switches it off at the load's end).
    pub caster: bool,
    /// Flag bits (word 0x5C) the game never writes on this node, leaving what its
    /// allocator found: `m_mtx_is_identity` (bit 29) of a node `new CNode` makes and
    /// `InitNodeParams` fills (a cell, the world, a copy -- nothing copies the bit).
    /// Held 0 here; not comparable.
    pub unset: u32,
    /// A light's `CLight::Read` (and `CLight::_Copy`'s): its colour (none: the `diffuse`
    /// key missing, the read's stack leftovers), its minimum range, its squared maximum.
    pub light: Option<LightData>,
    /// A matrix this side does not know (a SEAL's bone posed from the creation pose, which the
    /// anim set's bind sets and this side does not model: `chars`/`motion`).
    pub unknown: bool,
    /// `m_socom2_a0` (CNode's signed byte at 0xA0): the light scale NodeSetup takes for a lit
    /// atom (`shade / 127`; negative: full). The constructor's -1; a SEAL's is its tick's
    /// (CZSealBody's ground test: 127 * (1 - the AI map's interpolated shadow)), tick state.
    pub shade: i8,
    /// `m_Opacity` (0x9C): the constructor's 1.0 on every node the files make; a ZAnim's fade
    /// writes it (tick state: the objective's drop arrow, lane M8).
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LightData {
    pub diffuse: Option<[f32; 3]>,
    pub min_range: f32,
    pub max_range_sq: f32,
}

impl Node {
    /// `new CNode` (or a light, a lens flare) with these params, nothing else set.
    pub fn new(kind: Kind, name: Vec<u8>, params: [u8; PARAMS]) -> Node {
        Node {
            kind,
            name,
            params,
            region_mask: 0,
            model_name: None,
            visuals: vec![],
            dis: vec![],
            children: vec![],
            vid: 0,
            mesh: None,
            model: None,
            serial: None,
            character: false,
            caster: false,
            unset: 0,
            light: None,
            unknown: false,
            shade: -1,
            opacity: 1.0,
        }
    }
    pub fn ty(&self) -> u16 {
        u16::from_le_bytes([self.params[0x58], self.params[0x59]])
    }
    pub fn flags(&self) -> u32 {
        u32::from_le_bytes(self.params[0x5C..0x60].try_into().unwrap())
    }
    pub fn set_flags(&mut self, f: u32) {
        self.params[0x5C..0x60].copy_from_slice(&f.to_le_bytes());
    }
    pub fn set_ty(&mut self, t: u16) {
        self.params[0x58..0x5A].copy_from_slice(&t.to_le_bytes());
    }
    pub fn set_matrix(&mut self, m: &[f32; 16]) {
        for (i, x) in m.iter().enumerate() {
            self.params[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
        }
    }
    pub fn matrix(&self) -> [f32; 16] {
        std::array::from_fn(|i| f32::from_le_bytes(self.params[4 * i..4 * i + 4].try_into().unwrap()))
    }
    /// The box, min then max.
    pub fn bbox(&self) -> [f32; 6] {
        std::array::from_fn(|i| f32::from_le_bytes(self.params[0x40 + 4 * i..0x44 + 4 * i].try_into().unwrap()))
    }
    /// `GetMesh`: the first visual, if it is a mesh (type 1).
    pub fn is_mesh(&self) -> bool {
        self.visuals.first().is_some_and(|v| v.borrow().ty == 1)
    }
    /// Every node, preorder.
    pub fn walk(&self, f: &mut impl FnMut(&Node)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }
    /// Every node, preorder, mutably.
    pub fn walk_mut(&mut self, f: &mut impl FnMut(&mut Node)) {
        f(self);
        for c in &mut self.children {
            c.walk_mut(f);
        }
    }
    /// `CNode::FindChild(name, deep)`: among the children (exact name), then below
    /// each in turn -- never the node itself.
    pub fn find_child_mut(&mut self, name: &[u8]) -> Option<&mut Node> {
        let i = self.children.iter().position(|c| c.name == name);
        match i {
            Some(i) => Some(&mut self.children[i]),
            None => self.children.iter_mut().find_map(|c| c.find_child_mut(name)),
        }
    }
}

/// `InitNodeParams(p, 0)` but the box (left as found; see the module's note),
/// which `CNode()` then zeroes: type 1; active, lit, fogged, clipped; the unit matrix.
pub fn default_params() -> [u8; PARAMS] {
    let mut p = [0u8; PARAMS];
    for i in 0..4 {
        p[4 * (5 * i)..4 * (5 * i) + 4].copy_from_slice(&1f32.to_le_bytes());
    }
    p[0x58] = 1;
    let w: u32 = 1 | 1 << 4 | 1 << 6 | 1 << 31;
    p[0x5C..0x60].copy_from_slice(&w.to_le_bytes());
    p
}

/// What resolves an instance's `model_name`: `CNode::CreateInstance(io)`'s
/// `CWorld::GetModel(name)`, then `CreateInstance(model, 0, 0)` -- the model's copy,
/// listed on the model (the world's [`crate::world`] does both). `Ok(None)` skips
/// the instance, as the game does for a model it has not loaded; `Err` refuses the
/// read (a copy the game would make out of memory the data does not describe).
pub trait Models {
    fn instance(&mut self, name: &[u8]) -> Result<Option<Node>, Refused>;
}

/// A read this side will not follow (see the module that says so).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refused;

/// No models loaded (the oracle's op 12: no library).
pub struct NoModels;
impl Models for NoModels {
    fn instance(&mut self, _: &[u8]) -> Result<Option<Node>, Refused> {
        Ok(None)
    }
}

struct Reader<'a, 'm> {
    zar: &'a Zar,
    models: RefCell<&'m mut dyn Models>,
}

fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

impl<'a> Reader<'a, '_> {
    fn fetch(&self, key: &Key, name: &[u8], size: usize) -> Fetched<'a> {
        match key.find(name) {
            Some(k) => self.zar.fetch_size(k, size),
            None => Fetched::Failed, // Fetch(0, ...): OpenKey(0) answers 0
        }
    }

    /// `Fetch(name, &int)` into a value that keeps `old` unless read.
    fn fetch_u32(&self, key: &Key, name: &[u8], old: u32) -> u32 {
        match self.fetch(key, name, 4) {
            Fetched::Read(b) => word(b),
            _ => old,
        }
    }

    /// `Fetch(name, char **)`: GetSize > 0, the key's bytes as a C string.
    fn fetch_string(&self, key: &Key, name: &[u8]) -> Option<Vec<u8>> {
        let k = key.find(name)?;
        if k.size <= 0 {
            return None;
        }
        match self.zar.fetch_size(k, k.size as usize) {
            Fetched::Read(b) => Some(b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())].to_vec()),
            _ => None,
        }
    }

    /// `nparams` over the defaults: refused unless read whole.
    fn nparams(&self, key: &Key) -> Option<[u8; PARAMS]> {
        match self.fetch(key, b"nparams", PARAMS) {
            Fetched::Read(b) => b.try_into().ok(),
            _ => None,
        }
    }

    /// `CVisual::Create` over a visual's key: `Ok(None)` for a `vtype` it does not make.
    fn visual(&self, key: &Key) -> Option<Visual> {
        let vtype = match self.fetch(key, b"vtype", 4) {
            Fetched::Read(b) => word(b) as i32,
            _ => -1,
        };
        let ctor_ty = match vtype {
            -1 | 0 => -1i8,
            1 => 1,
            2 => 2,
            _ => return None,
        };
        let matrix_id = (vtype == 2).then(|| self.fetch_u32(key, b"matrix_id", 0xABCD));
        let vparams: Option<[u8; 0x18]> = match self.fetch(key, b"vparams", 0x18) {
            Fetched::Read(b) => b.try_into().ok(),
            _ => None,
        };
        const CTOR_FLAGS: u32 = 1 << 1 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 7 | 1 << 14 | 1 << 15 | 1 << 16 | 1 << 19;
        let (ty, flags) = match &vparams {
            Some(v) => (v[4] as i8, word(v)),
            None => (ctor_ty, CTOR_FLAGS),
        };
        // CVisual::Read's detail layers (a mesh's and a sub-mesh's Read is CVisual's)
        let count = self.fetch_u32(key, b"detail_cnt", 0);
        let details = if count == 0 {
            Details::None
        } else {
            match self.fetch(key, b"detail_size", 4) {
                Fetched::Read(b) => match self.fetch(key, b"detail_buff", word(b) as usize) {
                    Fetched::Read(block) => Details::Read {
                        count,
                        block: block.to_vec(),
                    },
                    _ => Details::Unread,
                },
                _ => Details::Unread,
            }
        };
        Some(Visual {
            ty,
            vtype,
            flags,
            vparams,
            matrix_id,
            key: key.name.clone().unwrap_or_default(),
            views: vec![],
            mdl: None,
            textures: vec![],
            details,
            detail_tex: vec![],
        })
    }

    /// `CDI::Create`: `Err` where the game reads what it never wrote.
    fn di(&self, key: &Key) -> Result<Option<Di>, ()> {
        let mut head: [u8; 12] = match self.fetch(key, b"params", 12) {
            Fetched::Read(b) => b.try_into().unwrap(),
            Fetched::Failed => return Ok(None),
            Fetched::Unread => return Err(()),
        };
        let mut w = word(&head[8..]);
        if w & 3 == 0 {
            w |= 3;
            head[8..12].copy_from_slice(&w.to_le_bytes());
        }
        let n = (w >> 2 & 0xff) as usize;
        match self.fetch(key, b"points", 16 * n) {
            Fetched::Read(b) => Ok(Some(Di {
                head,
                points: b
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .map(|q| std::array::from_fn(|i| f32::from_le_bytes(q[4 * i..4 * i + 4].try_into().unwrap())))
                    .collect(),
            })),
            Fetched::Failed => Ok(None),
            Fetched::Unread => Err(()),
        }
    }

    /// `ReadDataBegin`'s visuals and DIs, each flag `AddVisual` / `AddDI` turns on.
    fn data(&self, key: &Key, n: &mut Node) -> Option<()> {
        let mut f = n.flags();
        if let Some(vs) = key.find(b"visuals") {
            for k in &vs.children {
                if let Some(v) = self.visual(k) {
                    if v.flags & 1 != 0 && v.flags & 0x100 == 0 {
                        f |= F_TRANSPARENT;
                    }
                    if v.ty == 1 {
                        f |= F_HAS_MESH;
                    }
                    f |= F_HAS_VISUALS;
                    n.visuals.push(Rc::new(RefCell::new(v)));
                }
            }
        }
        if let Some(ds) = key.find(b"di") {
            for k in &ds.children {
                if let Some(d) = self.di(k).ok()? {
                    f |= F_HAS_DI;
                    n.dis.push(d);
                }
            }
        }
        n.set_flags(f);
        Some(())
    }

    /// `ReadChildren`: each child read and `AddChild`ed.
    fn children(&self, key: &Key, n: &mut Node, depth: u32) -> Option<()> {
        if let Some(cs) = key.find(b"children") {
            for k in &cs.children {
                if let Some(c) = self.read(k, depth + 1)? {
                    add_child(n, c);
                }
            }
        }
        Some(())
    }

    /// `CNode::Read(io, parent)`: `Some(None)` for a child the game does not make.
    fn read(&self, key: &Key, depth: u32) -> Option<Option<Node>> {
        if depth > 64 {
            return None;
        }
        let name = key.name.clone().unwrap_or_default();
        if let Fetched::Read(_) = self.fetch(key, b"NodeType", 4) {
            // the node-typed archive: a plain node, its matrix and box from their own keys
            let mut params = default_params();
            params[0x40..0x58].fill(0);
            if let Fetched::Read(b) = self.fetch(key, b"matrix", 64) {
                params[..64].copy_from_slice(b);
            }
            if let Fetched::Read(b) = self.fetch(key, b"bbox", 24) {
                params[0x40..0x58].copy_from_slice(b);
            }
            let mut n = Node::new(Kind::Node, name, params);
            self.data(key, &mut n)?;
            self.children(key, &mut n, depth)?;
            return Some(Some(n));
        }
        let params = self.nparams(key)?;
        let region_mask = self.fetch_u32(key, b"regionmask", 0);
        let ty = u16::from_le_bytes([params[0x58], params[0x59]]);
        let kind = match ty {
            TYPE_INSTANCE => Kind::Instance,
            1 | 5 => Kind::Node,
            TYPE_LIGHT => Kind::Light,
            TYPE_LENS_FLARE => Kind::LensFlare,
            _ => return Some(None),
        };
        if kind == Kind::Instance {
            return self.instance(key, params, region_mask);
        }
        let mut n = Node::new(kind.clone(), name, params);
        n.region_mask = region_mask;
        self.data(key, &mut n)?;
        if kind == Kind::Light {
            // CLight::Read: no children; SetMinRange then SetMaxRangeSq, each UpdateBBox: the box
            // +-max(sqrt(max_range_sq), min_range) (a range whose key is missing keeps the last value read)
            let mut v = 0f32;
            if let Fetched::Read(b) = self.fetch(key, b"min_range", 4) {
                v = f32::from_le_bytes(b.try_into().unwrap());
            }
            let min = v;
            if let Fetched::Read(b) = self.fetch(key, b"max_range_sq", 4) {
                v = f32::from_le_bytes(b.try_into().unwrap());
            }
            let diffuse = match self.fetch(key, b"diffuse", 12) {
                Fetched::Read(b) => Some(std::array::from_fn(|i| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))),
                _ => None,
            };
            n.light = Some(LightData {
                diffuse,
                min_range: min,
                max_range_sq: v,
            });
            let max = v.sqrt();
            let r = if max > min { max } else { min };
            for (i, x) in [-r, -r, -r, r, r, r].iter().enumerate() {
                n.params[0x40 + 4 * i..0x44 + 4 * i].copy_from_slice(&x.to_le_bytes());
            }
        } else {
            self.children(key, &mut n, depth)?;
        }
        Some(Some(n))
    }

    /// `CNode::CreateInstance(io)`: `Some(None)` when no such model is loaded. The
    /// instance is the model's copy ([`Models::instance`]), then the key's params
    /// over it whole (its copied flags with them) and its region, type 2, then its
    /// own visuals and DIs (`ReadDataBegin`, which names it after its key).
    fn instance(&self, key: &Key, params: [u8; PARAMS], region_mask: u32) -> Option<Option<Node>> {
        let Some(model_name) = self.fetch_string(key, b"model_name") else {
            return Some(None); // GetModel(0)
        };
        let made = self.models.borrow_mut().instance(&model_name);
        let Some(mut n) = made.ok()? else { return Some(None) };
        n.params = params;
        n.unset = 0;
        n.set_ty(TYPE_INSTANCE);
        n.region_mask = region_mask;
        n.name = key.name.clone().unwrap_or_default();
        self.data(key, &mut n)?;
        Some(Some(n))
    }
}

/// `CNode::AddChild(child)` as a read makes it: a child with `m_shadow` a shadow
/// caster, then listed; one with visuals marks the parent.
pub fn add_child(n: &mut Node, mut c: Node) {
    if c.flags() & F_SHADOW != 0 {
        c.caster = true;
    }
    if c.flags() & F_HAS_VISUALS != 0 {
        n.set_flags(n.flags() | F_HAS_VISUALS);
    }
    n.children.push(c);
}

/// `CModel::Create(io, 0)` over a model's key (the one under `models`).
pub fn read_model(zar: &Zar, key: &Key, models: &mut dyn Models) -> Option<Node> {
    let r = Reader {
        zar,
        models: RefCell::new(models),
    };
    if key.find(b"matrix").is_some() || key.find(b"bbox").is_some() {
        return None;
    }
    let params = r.nparams(key)?;
    let region_mask = r.fetch_u32(key, b"regionmask", 0);
    let mut n = Node::new(Kind::Model, key.name.clone().unwrap_or_default(), params);
    n.region_mask = region_mask;
    r.data(key, &mut n)?;
    r.children(key, &mut n, 0)?;
    Some(n)
}

/// `CNode::Read(io, parent)` over a key outside a model (the world's `light_list`
/// and `world_tree`): `Some(None)` for a node the game does not make. The node is
/// not yet added to its parent.
pub fn read_node(zar: &Zar, key: &Key, models: &mut dyn Models) -> Option<Option<Node>> {
    let r = Reader {
        zar,
        models: RefCell::new(models),
    };
    r.read(key, 0)
}
