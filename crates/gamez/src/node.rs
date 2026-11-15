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

pub const PARAMS: usize = 0x60;

pub const TYPE_INSTANCE: u16 = 2;
pub const TYPE_LIGHT: u16 = 8;
pub const TYPE_LENS_FLARE: u16 = 9;

pub const F_DYNAMIC_LIGHT: u32 = 1 << 2;
pub const F_TRANSPARENT: u32 = 1 << 7;
pub const F_HAS_DI: u32 = 1 << 12;
pub const F_HAS_VISUALS: u32 = 1 << 23;
pub const F_HAS_MESH: u32 = 1 << 24;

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
}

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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub name: Vec<u8>,
    pub params: [u8; PARAMS],
    pub region_mask: u32,
    /// An instance's model.
    pub model_name: Option<Vec<u8>>,
    pub visuals: Vec<Visual>,
    pub dis: Vec<Di>,
    pub children: Vec<Node>,
    /// `m_vid`: the view this node draws (the hookup sets an instance's).
    pub vid: i16,
    /// A mesh model's hookup (`hookupMesh`).
    pub mesh: Option<crate::vis::MeshHook>,
}

impl Node {
    pub fn ty(&self) -> u16 {
        u16::from_le_bytes([self.params[0x58], self.params[0x59]])
    }
    pub fn flags(&self) -> u32 {
        u32::from_le_bytes(self.params[0x5C..0x60].try_into().unwrap())
    }
    pub fn set_flags(&mut self, f: u32) {
        self.params[0x5C..0x60].copy_from_slice(&f.to_le_bytes());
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
        self.visuals.first().is_some_and(|v| v.ty == 1)
    }
    /// Every node, preorder.
    pub fn walk(&self, f: &mut impl FnMut(&Node)) {
        f(self);
        for c in &self.children {
            c.walk(f);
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

/// Something that resolves an instance's `model_name` (`CWorld::GetModel`): the
/// model's own node, which the instance copies. None skips the instance, as the
/// game does for a model it has not loaded.
pub trait Models {
    fn model(&self, name: &[u8]) -> Option<&Node>;
}

/// No models loaded (the oracle's op 12: no library).
pub struct NoModels;
impl Models for NoModels {
    fn model(&self, _: &[u8]) -> Option<&Node> {
        None
    }
}

struct Reader<'a> {
    zar: &'a Zar,
    models: &'a dyn Models,
}

fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}

impl Reader<'_> {
    fn fetch(&self, key: &Key, name: &[u8], size: usize) -> Fetched<'_> {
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
        Some(Visual {
            ty,
            vtype,
            flags,
            vparams,
            matrix_id,
            key: key.name.clone().unwrap_or_default(),
            views: vec![],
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
                    n.visuals.push(v);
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

    /// `ReadChildren`: each child read and `AddChild`ed (a child with visuals marks this node).
    fn children(&self, key: &Key, n: &mut Node, depth: u32) -> Option<()> {
        if let Some(cs) = key.find(b"children") {
            for k in &cs.children {
                if let Some(c) = self.read(k, depth + 1)? {
                    if c.flags() & F_HAS_VISUALS != 0 {
                        n.set_flags(n.flags() | F_HAS_VISUALS);
                    }
                    n.children.push(c);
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
            let mut n = Node {
                kind: Kind::Node,
                name,
                params,
                region_mask: 0,
                model_name: None,
                visuals: vec![],
                dis: vec![],
                children: vec![],
                vid: 0,
                mesh: None,
            };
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
            return Some(self.instance(key, params, region_mask));
        }
        let mut n = Node {
            kind: kind.clone(),
            name,
            params,
            region_mask,
            model_name: None,
            visuals: vec![],
            dis: vec![],
            children: vec![],
            vid: 0,
            mesh: None,
        };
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

    /// `CNode::CreateInstance(io)`: none when no such model is loaded. The instance
    /// is the model's copy (its visuals shared), its params and region the key's,
    /// type 2, then its own visuals and DIs.
    fn instance(&self, key: &Key, params: [u8; PARAMS], region_mask: u32) -> Option<Node> {
        let model_name = self.fetch_string(key, b"model_name");
        let m = self.models.model(model_name.as_deref()?)?;
        let mut n = m.clone();
        n.kind = Kind::Instance;
        n.params = params;
        n.params[0x58..0x5A].copy_from_slice(&TYPE_INSTANCE.to_le_bytes());
        n.region_mask = region_mask;
        n.model_name = model_name;
        n.name = key.name.clone().unwrap_or_default();
        // (the copy's exact rules -- CNode::_Copy, CreateInstance(model, ...) -- are op 14's)
        self.data(key, &mut n)?;
        Some(n)
    }
}

/// `CModel::Create(io, 0)` over a model's key (the one under `models`).
pub fn read_model(zar: &Zar, key: &Key, models: &dyn Models) -> Option<Node> {
    let r = Reader { zar, models };
    if key.find(b"matrix").is_some() || key.find(b"bbox").is_some() {
        return None;
    }
    let params = r.nparams(key)?;
    let region_mask = r.fetch_u32(key, b"regionmask", 0);
    let mut n = Node {
        kind: Kind::Model,
        name: key.name.clone().unwrap_or_default(),
        params,
        region_mask,
        model_name: None,
        visuals: vec![],
        dis: vec![],
        children: vec![],
        vid: 0,
        mesh: None,
    };
    r.data(key, &mut n)?;
    r.children(key, &mut n, 0)?;
    Some(n)
}
