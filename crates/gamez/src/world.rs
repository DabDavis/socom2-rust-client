//! A map loaded as `LoadWorld(<db>)` loads it (Apps/FTS/database.cpp) after the
//! engine's start-up: `CSaveLoad::Load` and the library loaders
//! (znode/node_saveload.cpp), `CAssetMgr` / `CAssetList` / `CAssetLib`
//! (node_assetlib.cpp), the copies `CNode::_Copy`, `CopyParams` and
//! `CreateInstance(model, ..)` (node_main.cpp, node_model.cpp), the world's
//! `AddChild`, `DismemberWorldModel`, `GenerateLandmarkList`,
//! `UpdateShadowCasters` (node_world.cpp), `InheritRegionMasks`, the grid's cells
//! (grid_main.cpp, grid_cell.cpp) and `ReadClutter`'s model flags.
//!
//! **The order.** The world's .zed (`/run/<mp|sp>/<db>/<db>.zed`) opened at the
//! world's version; the world made (type 6, its name the database's); its grid's
//! cells (`grid_params`, 8 x 8 of 640 by default) made its children, `cell%06d`
//! by index; each `assetlibs` key a library (`GetLoadedLibRef`: one already
//! listed by its name -- separators ignored -- or its last component is reused,
//! else a new one loaded): its `_txr` (the render phase, a character set's 3..10
//! made 16, each texture read unless some library has its name), `_pal` (every
//! key a palette) and `_geo` (each model created and added unless some library has
//! its name -- any case); then `light_list` and `world_tree`'s nodes as the world's
//! children; the map's `clutter.zar` marking the models it names as clutter. Then
//! LoadWorld: each autoloaded library's models hooked up out of its `_mdl.zed`
//! (`worldmodel` out of `worl_mdl.zed`) with every library's textures loaded; the
//! world model's children made the world's and the model deleted; the landmarks
//! taken out of the tree; the region masks inherited; the shadow casters switched
//! off.
//!
//! **Instances.** A model key's child with a `model_name` is a copy of that model
//! as it stands when the key is read -- found among the models loaded EARLIER, so
//! none of its own library's later keys, nor itself -- listed on the model's
//! `m_list` (the order the hookup numbers their views by). The copy (`_Copy`) takes
//! the node's params (`InitNodeParams`: the 13 bits at 0x5A cleared, bit 29 of
//! the flags -- `m_mtx_is_identity`, which nothing copies -- left as `new CNode`
//! found it, see [`MTX_IS_IDENTITY_OF_A_COPY`]), its name, region, view, model; its
//! plain visuals shared ([`crate::node::VisRef`]); its DIs; each child copied, an
//! instance child made anew from ITS model and given the child's params. Then the
//! key's params replace the copy's whole, type 2, and the key's own visuals added.
//!
//! **Refused** (`None`): the game reading what the data does not describe -- a
//! mesh or sub-mesh visual copied (`CMesh::Clone` reads the level of detail's
//! select block, which no hookup has set yet: null), a common-character world
//! child with no library of that render phase (`AddTextureAssetCharacter` reads
//! through the null library), a shadow caster whose first visual lists no texture
//! (`UpdateShadowCasters` reads `m_tex_list[0]`), a grid of 8,192 cells or more
//! (the atom pool runs out: a null atom written), a landmark deeper than the
//! matrix stack (64), anything the readers under it refuse.
//!
//! **Not modelled**, because nothing op 14 reports depends on it: the grid's atoms
//! for the world's other nodes (their count is not checked against the pool), the
//! scrolling textures' registrations, the LOD and material tables, the clutter
//! props, the lights' world positions, the bones, the texture buffers.

use crate::files::Files;
use crate::node::{
    self, F_BUMPMAP, F_CHAR_COMMON, F_CLUTTER, F_DYNAMIC_LIGHT, F_DYNAMIC_MOTION, F_HAS_DI, F_HAS_VISUALS, F_LANDMARK, F_SHADOW,
    F_TRANSPARENT, Kind, Node, PARAMS, Refused, TYPE_INSTANCE,
};
use crate::vis::{InstanceView, Mdl, Textures};
use crate::zar::{Fetched, Zar};
use std::collections::HashMap;
use std::rc::Rc;

/// `CHARSETCOMMON`: the render phase whose models' instances are common characters.
pub const CHARSETCOMMON: i32 = 2;
/// `CHARSETCUSTOM`: what a character set's phase (3..10) is made on load.
pub const CHARSETCUSTOM: i32 = 16;

/// Bit 29 of the flags (`m_mtx_is_identity`): `InitNodeParams` sets every flag but
/// this one, so a node the game makes rather than reads (a cell, the world, a copy)
/// holds what the allocator left in `new CNode`'s memory -- 0 on the oracle's first
/// world, set on some cells of the next. Held 0 here and marked [`Node::unset`].
pub const F_MTX_IS_IDENTITY: u32 = 1 << 29;

/// A library (`CAssetLib`).
#[derive(Debug)]
pub struct Lib {
    /// `m_name`: as the `assetlibs` key spells it.
    pub name: Vec<u8>,
    pub autoload: bool,
    /// `m_renderphase` (-1 where the `renderphase` key held too few bytes to read).
    pub phase: i32,
    /// `m_textures`: the names of the textures this library took.
    pub textures: Vec<Vec<u8>>,
    /// `m_palettes`: how many.
    pub palettes: usize,
    pub models: Vec<Model>,
    /// The textures themselves, as `CTexture::Read` left them (`textures`' order).
    pub texdata: Vec<crate::tex::Texture>,
    /// The palettes, `m_palettes`' order: each as `CTexPalette::Read` left it, `None` where Read
    /// answered false (the palette is listed all the same, its id then the constructor's
    /// `m_palId` counter -- the history of every palette made before it, which nothing here keeps).
    pub paldata: Vec<Option<crate::tex::Palette>>,
}

impl Lib {
    /// `RootName`: after the last separator.
    pub fn root_name(&self) -> &[u8] {
        root_name(&self.name)
    }
    /// `IsNamed`: equal once every separator is skipped.
    fn is_named(&self, name: &[u8]) -> bool {
        is_named(&self.name, name)
    }
}

/// A library's model (`CModel`).
#[derive(Debug)]
pub struct Model {
    pub node: Node,
    /// `m_bForceExport` (the constructor's 0; nothing on the load sets it).
    pub force: bool,
    /// `m_list`: its instances, by [`Node::serial`].
    pub list: Vec<u32>,
}

/// `CAssetMgr::m_assets`, and the models no library took (`AddModel` refuses a
/// name some library has: the model is never freed, and its instances stay on
/// their models' lists).
#[derive(Debug, Default)]
pub struct Assets {
    pub libs: Vec<Lib>,
    pub leaked: Vec<Node>,
    serial: u32,
}

fn root_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&c| c == b'/' || c == b'\\') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

fn is_named(mine: &[u8], name: &[u8]) -> bool {
    if mine == name {
        return true;
    }
    let sep = |c: u8| c == b'/' || c == b'\\';
    let (mut i, mut j) = (name.len() as isize - 1, mine.len() as isize - 1);
    loop {
        while i >= 0 && sep(name[i as usize]) {
            i -= 1;
        }
        while j >= 0 && sep(mine[j as usize]) {
            j -= 1;
        }
        if i >= 0 && j >= 0 {
            if name[i as usize] != mine[j as usize] {
                return false;
            }
            i -= 1;
            j -= 1;
        } else {
            return i == j;
        }
    }
}

/// `FilterAssetLibFolder`: a library's folder under `run/`.
pub fn asset_lib_folder(name: &[u8]) -> Vec<u8> {
    let sep = |c: u8| c == b'/' || c == b'\\';
    let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|w| w == needle);
    let mut out = vec![];
    if let Some(at) = find(name, b"common/assetlib/local/") {
        // (the game skips 22 bytes from the name's start, wherever the match was)
        let _ = at;
        out.extend_from_slice(b"common/");
        let mut p = 22.min(name.len());
        while p < name.len() && !sep(name[p]) && name[p] != 0 {
            out.push(name[p]);
            p += 1;
        }
    } else {
        let mut p = 0;
        while p < name.len() && sep(name[p]) {
            p += 1;
        }
        while p < name.len() && !sep(name[p]) {
            out.push(name[p]);
            p += 1;
        }
        if find(name, b"sp/m").is_some() || find(name, b"mp/m").is_some() {
            // the separator copied, then the next component (a NUL there: the game copies it
            // and reads on past the name's end -- not on the disc)
            if p < name.len() {
                out.push(name[p]);
                p += 1;
            }
            while p < name.len() && !sep(name[p]) {
                out.push(name[p]);
                p += 1;
            }
        }
    }
    out
}

/// A library's file: `run/<folder>/<root, cut to four>_<kind>.zed`.
fn lib_file(lib: &[u8], kind: &str) -> String {
    let root = root_name(lib);
    let root = &root[..root.len().min(4)];
    format!(
        "run/{}/{}{kind}.zed",
        String::from_utf8_lossy(&asset_lib_folder(lib)),
        String::from_utf8_lossy(root)
    )
}

impl Assets {
    /// `CAssetList::FindLib(name)`: by `IsNamed`, else by root name.
    pub fn find_lib(&self, name: &[u8]) -> Option<usize> {
        self.libs
            .iter()
            .position(|l| l.is_named(name))
            .or_else(|| self.libs.iter().position(|l| l.root_name() == name))
    }

    /// `FindLib(_RenderPhase)`.
    pub fn find_lib_phase(&self, phase: i32) -> Option<usize> {
        self.libs.iter().position(|l| l.phase == phase)
    }

    /// `CAssetList::GetModel(name)` (any case; names are unique across the libraries
    /// in any case, so the cache it keeps changes nothing): (library, model).
    pub fn find_model(&self, name: &[u8]) -> Option<(usize, usize)> {
        self.libs.iter().enumerate().find_map(|(l, lib)| {
            lib.models
                .iter()
                .position(|m| m.node.name.eq_ignore_ascii_case(name))
                .map(|m| (l, m))
        })
    }

    /// `CAssetList::GetTexHandle(name)`: the first library's of that name, any case.
    pub fn find_texture(&self, name: &[u8]) -> Option<u32> {
        self.libs.iter().enumerate().find_map(|(l, lib)| {
            lib.textures
                .iter()
                .position(|t| t.eq_ignore_ascii_case(name))
                .map(|t| (l as u32) << 16 | t as u32)
        })
    }

    /// `GetLoadedLibRef(name)`: one listed, or a new one loaded (all three archives).
    fn lib_ref(&mut self, files: &mut Files, name: &[u8]) -> Option<usize> {
        if let Some(i) = self.find_lib(name) {
            return Some(i);
        }
        self.libs.push(Lib {
            name: name.to_vec(),
            autoload: true,
            phase: 0,
            textures: vec![],
            palettes: 0,
            models: vec![],
            texdata: vec![],
            paldata: vec![],
        });
        let i = self.libs.len() - 1;
        self.load_lib(files, i)?;
        Some(i)
    }

    /// `LoadAssetLib_PS2(world, lib, 255)`: textures, palettes, models.
    fn load_lib(&mut self, files: &mut Files, i: usize) -> Option<()> {
        let name = self.libs[i].name.clone();
        if let Some(z) = open_zed(files, &lib_file(&name, "_txr"), crate::WORLD_VERSION) {
            // LoadTextures_PS2
            let mut phase = -1i32;
            if let Some(k) = z.root.find(b"renderphase") {
                match z.fetch_size(k, 4) {
                    Fetched::Read(b) => phase = i32::from_le_bytes(b.try_into().unwrap()),
                    Fetched::Unread => {}
                    Fetched::Failed => phase = i32::MIN,
                }
            } else {
                phase = i32::MIN;
            }
            if phase != i32::MIN {
                self.libs[i].phase = if (3..11).contains(&phase) { CHARSETCUSTOM } else { phase };
            }
            if let Some(ts) = z.root.find(b"textures") {
                for k in &ts.children {
                    let tname = k.name.clone().unwrap_or_default();
                    if self.find_texture(&tname).is_some() {
                        continue;
                    }
                    // (Read failing deletes the texture: every disc texture reads, and where this
                    // side cannot follow Read it refuses)
                    let t = crate::tex::read_texture(&z, k)?;
                    self.libs[i].textures.push(tname);
                    self.libs[i].texdata.push(t);
                }
            }
        }
        if let Some(z) = open_zed(files, &lib_file(&name, "_pal"), crate::WORLD_VERSION) {
            // LoadPalettes_PS2: each key a palette, added whether its Read answers or not
            let pals: Vec<_> = z
                .root
                .find(b"palettes")
                .map_or(vec![], |p| p.children.iter().map(|k| crate::tex::read_palette(&z, k)).collect());
            self.libs[i].palettes = pals.len();
            self.libs[i].paldata = pals;
        }
        if let Some(z) = open_zed(files, &lib_file(&name, "_geo"), crate::WORLD_VERSION) {
            // LoadModels_PS2
            if let Some(ms) = z.root.find(b"models") {
                for k in &ms.children {
                    let mut mk = Maker { assets: self };
                    let m = node::read_model(&z, k, &mut mk)?;
                    if self.find_model(&m.name).is_some() {
                        self.leaked.push(m);
                    } else {
                        self.libs[i].models.push(Model {
                            node: m,
                            force: false,
                            list: vec![],
                        });
                    }
                }
            }
        }
        Some(())
    }
}

/// `CSaveLoad`'s `OpenZed`: the archive at `dir`, mode 1, padded 16.
fn open_zed(files: &mut Files, name: &str, dir: i32) -> Option<Zar> {
    Zar::open(&files.open(name)?, dir, 1)
}

/// The instance maker the readers call: `CreateInstance(GetModel(name), 0, 0)`.
struct Maker<'a> {
    assets: &'a mut Assets,
}

impl node::Models for Maker<'_> {
    fn instance(&mut self, name: &[u8]) -> Result<Option<Node>, Refused> {
        let Some(at) = self.assets.find_model(name) else { return Ok(None) };
        let mut regs = vec![];
        let n = create_instance(self.assets, at, &mut regs)?;
        self.assets.serial += regs.len() as u32;
        for (l, m, serial) in regs {
            self.assets.libs[l].models[m].list.push(serial);
        }
        Ok(Some(n))
    }
}

/// `CNode::CreateInstance(model, ..)`: the model's copy, its model and model name
/// the model's, type 2; a common character's marked. Its serial (and those of
/// the instances the copy made) noted in `regs` in the order `AddInstance` lists
/// them: the copy's own after those inside it.
pub(crate) fn create_instance(a: &Assets, (l, m): (usize, usize), regs: &mut Vec<(usize, usize, u32)>) -> Result<Node, Refused> {
    let model = &a.libs[l].models[m].node;
    let mut n = copy(a, model, regs)?;
    let serial = a.serial + regs.len() as u32;
    regs.push((l, m, serial));
    n.serial = Some(serial);
    n.model = Some(model.name.clone());
    n.model_name = Some(model.name.clone());
    n.kind = Kind::Instance;
    n.set_ty(TYPE_INSTANCE);
    if a.libs[l].phase == CHARSETCOMMON {
        n.character = true;
        n.set_flags(n.flags() | F_BUMPMAP);
    }
    Ok(n)
}

/// `InitNodeParams(to, from)` over a new node: every field but the 13 bits at 0x5A
/// (cleared) and bit 29 of the flags (the new node's).
fn init_params_from(from: &[u8; PARAMS]) -> [u8; PARAMS] {
    let mut p = *from;
    let w58 = u32::from_le_bytes(p[0x58..0x5C].try_into().unwrap()) & 0x0007_FFFF;
    p[0x58..0x5C].copy_from_slice(&w58.to_le_bytes());
    let f = u32::from_le_bytes(p[0x5C..0x60].try_into().unwrap()) & !F_MTX_IS_IDENTITY;
    p[0x5C..0x60].copy_from_slice(&f.to_le_bytes());
    p
}

/// `CopyParams(from, to)` onto a node.
fn copy_params(from: &Node, to: &mut Node) {
    to.params = init_params_from(&from.params);
    to.name = from.name.clone();
    to.model_name = from.model_name.clone();
    if matches!(to.ty(), 2 | 3) {
        to.model = from.model.clone(); // SetModel: only an instance's or a cross-reference's
    }
    to.region_mask = from.region_mask;
    to.character = from.character;
    if from.character {
        to.set_flags(to.flags() | F_BUMPMAP);
    }
    to.vid = from.vid;
}

/// `CNode::_Copy(0)`: see the module's note.
fn copy(a: &Assets, src: &Node, regs: &mut Vec<(usize, usize, u32)>) -> Result<Node, Refused> {
    let mut to = Node::new(src.kind.clone(), vec![], [0; PARAMS]);
    to.unset = F_MTX_IS_IDENTITY;
    if to.kind == Kind::Model {
        to.kind = Kind::Node; // a model's copy is a plain node until CreateInstance types it
    }
    copy_params(src, &mut to);
    to.light = src.light.clone(); // CLight::_Copy: the ranges and the colour
    let mut f = to.flags();
    for v in &src.visuals {
        let b = v.borrow();
        // AddVisual: shared, counted -- but a mesh, cloned (CMesh::Clone: its own levels and
        // matrices, `Node::mesh` the source's hookup), and a sub-mesh, made anew over the clone
        if b.flags & 1 != 0 && b.flags & 0x100 == 0 {
            f |= F_TRANSPARENT;
        }
        f |= F_HAS_VISUALS;
        match b.ty {
            1 => {
                f |= node::F_HAS_MESH;
                to.visuals.push(Rc::new(std::cell::RefCell::new(b.clone())));
                to.mesh = src.mesh.clone();
            }
            2 => to.visuals.push(Rc::new(std::cell::RefCell::new(b.clone()))),
            _ => to.visuals.push(Rc::clone(v)),
        }
    }
    if !src.dis.is_empty() {
        f |= F_HAS_DI;
    }
    to.set_flags(f);
    to.dis = src.dis.clone();
    for c in &src.children {
        let made = if c.ty() == TYPE_INSTANCE {
            // CreateInstance(child->m_model, ..), then the child's params over it
            match c.model.as_deref().and_then(|name| find_model_exact(a, name)) {
                Some(at) => {
                    let mut n = create_instance(a, at, regs)?;
                    copy_params(c, &mut n);
                    Some(n)
                }
                None => None,
            }
        } else {
            Some(copy(a, c, regs)?)
        };
        if let Some(n) = made {
            node::add_child(&mut to, n);
        }
    }
    Ok(to)
}

/// A nested instance's model: the one its `m_model` points at (by its own spelling).
fn find_model_exact(a: &Assets, name: &[u8]) -> Option<(usize, usize)> {
    a.libs
        .iter()
        .enumerate()
        .find_map(|(l, lib)| lib.models.iter().position(|m| m.node.name == name).map(|m| (l, m)))
}

impl Textures for Assets {
    fn find(&self, name: &[u8]) -> Option<u32> {
        self.find_texture(name)
    }
}

/// Where an instance sits: its tree and the path of child indices to it.
#[derive(Clone, Debug)]
enum Root {
    Lib(usize, usize),
    Leaked(usize),
    World,
}

fn index_serials(n: &Node, root: &Root, path: &mut Vec<usize>, out: &mut HashMap<u32, (Root, Vec<usize>)>) {
    if let Some(s) = n.serial {
        out.insert(s, (root.clone(), path.clone()));
    }
    for (i, c) in n.children.iter().enumerate() {
        path.push(i);
        index_serials(c, root, path, out);
        path.pop();
    }
}

fn at_path<'a>(mut n: &'a mut Node, path: &[usize]) -> &'a mut Node {
    for &i in path {
        n = &mut n.children[i];
    }
    n
}

/// A loaded world: what op 14 reports.
pub struct World {
    /// LoadWorld's answer: the last archive the hookups opened opened.
    pub loaded: bool,
    /// The world's tree (type 6, its children the cells first).
    pub tree: Node,
    /// `m_landmarks`.
    pub landmarks: Vec<Node>,
    /// Each hookup's archive, as the hookups left it ([`crate::node::Visual::mdl`] indexes it).
    pub mdls: Vec<Mdl>,
    /// `theTextureFXManager`: the scrolling textures' effects (LoadWorld's bands).
    pub texfx: crate::texfx::Manager,
    /// `cameras`/`camera`: the 0x90 bytes of tag_CAMERA_PARAMS `CSaveLoad::Load` reads
    /// over the camera's defaults (`None`: no such key; `Some(Err)`: a key shorter than
    /// the read).
    pub camera: Option<Result<[u8; 0x90], ()>>,
    /// `GlobalLighting`'s 0x70 bytes over the world's defaults (`m_gLight`: three
    /// directions, three colours, the ambient), or the defaults.
    pub global_light: [f32; 28],
    /// `LOD_Object`: the bands (`CLOD_band`, 0x20 bytes each) `m_LOD_Object.Read` reads
    /// whole; `None` where the key's size is no multiple of a band (the read overruns).
    pub lod: Option<Vec<[u8; 0x20]>>,
    /// `Material_Palette`: `m_Material_Object.Read`'s bands, in order.
    pub materials: Vec<Material>,
    /// `CVisual::m_specMapTexture`: LoadWorld's last texture of an autoloaded library (not
    /// the font's) whose name holds "map" and "specular_map".
    pub spec_map_texture: Option<u32>,
    /// `grid_params`' cell size and counts (x, z): the grid's origin is the world's box's
    /// minimum when it is made, 0.
    pub grid: (f32, i32, i32),
    /// The grid itself: each cell's atoms and clutter ([`crate::grid`]).
    pub cells: crate::grid::Grid,
    /// `m_numNoFarClipNodes` (GenerateLandmarkList's count).
    pub no_far_clip: u32,
    /// The world children that are SEALs (`Seal::enter_world`): each one's cloned mesh, by the
    /// child's index (`CMesh::Clone` and `CreateLODs`' levels, its palette).
    pub clones: std::collections::HashMap<usize, crate::chars::MeshLods>,
    /// `m_TextureAssetCharacters`: the character texture sets in list order
    /// (`CWorld::AddTextureAssetCharacter`, which the texture manager runs: `texmgr`).
    pub char_sets: Vec<CharSet>,
    /// `m_shadows`' count: a player's SEAL adds one (`AddShadow`, with its light map).
    pub shadows: u32,
    /// `m_shadows` themselves (`CRenderMap`s), which are also `m_lightMaps` (the world's only
    /// light maps on the disc: `CRenderMap`'s constructor's `AddLightMap`), in order.
    pub render_maps: Vec<RenderMap>,
    /// `m_shadow_vector`: `ShadowVector` (12 bytes, else zero) normalised by `CPnt3D::Normalize`
    /// (`CSaveLoad::Load`; the constructor's (1, -1, 1) is overwritten).
    pub shadow_vector: [f32; 3],
    /// `m_night_mission` (lane pplayer8): `NightMission` (an int, else 0) != 0 (`CSaveLoad::Load`) --
    /// the zoom's night vision (`IncrZoomState` / `DecrZoomState`) and the starlight scope.
    pub night_mission: bool,
    /// `m_shadow_weight`: `ShadowWeight`, else 0.25.
    pub shadow_weight: f32,
    /// `m_default_soiltype_name`: `DefaultMaterial` (CZAR::Fetch's string: the key's bytes to the
    /// first NUL), the material CMission::Open makes the default (`SetDefaultMaterial`).
    pub default_material: Option<Vec<u8>>,
}

/// `zVid_Init`'s `textureBaseAddr` (GS blocks of 64 words): the shadow texture's place (the world's
/// constructor's `LoadGS(addr | 0x80000000, ..)`) and `CTexture::m_baseAddress`.
pub const TEXTURE_BASE: u32 = 11200;

/// The shadow texture (`m_shadowTex[0..4]`, all one `CTexture` "ShadowX_0": 256 x 256, PSMCT16, at
/// the texture base), as the frame's texture id: its select is `SetupSpecialTextures`' (six
/// registers: TEX0, TEX1, TEXA, CLAMP, ALPHA -- [`shadow_select`]).
pub const SHADOW_TEX: u32 = u32::MAX;
pub const SHADOW_TEX_W: u32 = 256;
pub const SHADOW_TEX_PSM: u32 = 2;

/// `CTexture::SetupSpecialTextures` for "ShadowX_0": the GIF tag (NLOOP 5, EOP, NREG 1, A+D; word 3
/// the texture itself, left 0 here) and the five register pairs.
pub fn shadow_select() -> [[u32; 4]; 6] {
    let po2 = |v: u32| 31 - v.leading_zeros();
    let w = SHADOW_TEX_W;
    let tbw = if w > 64 { w / 64 } else { 1 };
    let tex0 = TEXTURE_BASE as u64 | (tbw as u64) << 14 | (SHADOW_TEX_PSM as u64) << 20 | (po2(w) as u64) << 26 | (po2(w) as u64) << 30 | 1 << 34;
    // ALPHA (2, 1, 0, 1, 0): the shadow's blend
    let alpha: u64 = 2 | 1 << 2 | 1 << 6;
    let pair = |v: u64, r: u32| [v as u32, (v >> 32) as u32, r, 0];
    [
        [5 | 0x8000, 0x1000_0000, 0xE, 0],
        pair(tex0, 6),
        pair(0x61, 0x14),
        pair(0x80 << 32, 0x3B),
        pair(5, 8),
        pair(alpha, 0x42),
    ]
}

/// A shadow: `CRenderMap` (node_shadow.cpp), which is its own light map (`m_lightmap == this`),
/// made by `CWorld::AddShadow` for a player's SEAL (PostCreateSeal) -- what the constructor leaves.
/// The per-frame part (`Update`'s view from the light, the box, the light's place and range) is
/// the frame's (`pkt::frame`).
#[derive(Clone, Debug)]
pub struct RenderMap {
    /// The world child casting it (`m_node`, the SEAL's instance; also the light map's
    /// `m_instance`).
    pub child: usize,
    /// "render_map_%d" by the maps made so far in the run (`data_0045C310`).
    pub name: Vec<u8>,
    /// `m_size` (the texture's width less 2) and `m_bias` (1 - 1 / size).
    pub size: f32,
    pub bias: f32,
    /// `m_axis`: the shadow direction crossed with the unit axis along its component nearest
    /// zero, normalised. **The constructor leaves `up`'s other lanes uninitialised** (the
    /// original's stack): they are taken as 0 here -- the port's are its stack's leftovers (op 50
    /// reports its `m_axis`; on M51 its x lane is 2.1e-32 against this side's 0).
    pub axis: [f32; 4],
    /// The light: `SetRange(1, 30)`'s minimum (the maximum is Update's), the opacity (255 times
    /// the world's shadow weight), the colour (CLight's 128 grey).
    pub min_range: f32,
    pub opacity: f32,
    pub diffuse: [f32; 3],
    /// The 208-byte packet's words the constructor writes over `data_003DFD40`'s template (by
    /// 64-bit index): FRAME, SCISSOR, the clear sprite's RGBAQ and corners, XYOFFSET.
    pub patch: Vec<(usize, u64)>,
}

impl RenderMap {
    /// `new CRenderMap(node, RENDER_MAP_SHADOW, m_shadowTex[k])` as AddShadow makes the k-th.
    pub fn new(world: &World, child: usize) -> RenderMap {
        let k = world.render_maps.len();
        let width = SHADOW_TEX_W as i32 as f32;
        let size_u = width as u32;
        let size = width - 2.0;
        let bias = 1.0 - 1.0 / size;
        let v = world.shadow_vector;
        let dir = [v[0], v[1], v[2], 0.0f32];
        let mut best = dir[0].abs();
        let mut axis = 0;
        if dir[1].abs() < best {
            axis = 1;
            best = dir[1].abs();
        }
        if dir[2].abs() < best {
            axis = 2;
        }
        let mut up = [0f32; 4];
        up[axis] = 1.0;
        // sceVu0OuterProduct(m_axis, dir, up); sceVu0Normalize(m_axis, m_axis)
        let x = dir[1] * up[2] - up[1] * dir[2];
        let y = dir[2] * up[0] - up[2] * dir[0];
        let z = dir[0] * up[1] - up[0] * dir[1];
        let mut s = x * x;
        s += y * y;
        s += z * z;
        let q = 1.0f32 / (0.0f32 + s.sqrt());
        let m_axis = [x * q, y * q, z * q, 0.0];
        let gsaddr = TEXTURE_BASE as u64;
        let patch = vec![
            (2, (gsaddr * 64) / 2048 | ((size_u >> 6) as u64) << 16 | (SHADOW_TEX_PSM as u64) << 24),
            (12, ((size_u - 1) as u64) << 16 | ((size_u - 1) as u64) << 48),
            (18, 0),
            (20, ((size_u << 4) as u64) | ((size_u << 4) as u64) << 16),
            (22, (((2048 - (size_u >> 1)) << 4) as u64) | (((2048 - (size_u >> 1)) << 4) as u64) << 32),
            (24, 1 | ((size_u - 2) as u64) << 16 | 1 << 32 | ((size_u - 2) as u64) << 48),
        ];
        RenderMap {
            child,
            name: format!("render_map_{k}").into_bytes(),
            size,
            bias,
            axis: m_axis,
            min_range: 1.0,
            opacity: 255.0 * world.shadow_weight,
            diffuse: [128.0; 3],
            patch,
        }
    }
}

/// A character texture set (`CTextureAssetCharacters`): its library, the world children drawn
/// with it, its own buffer when it has one (the texture manager's index; `None` for a set of the
/// library's phase buffers), the buffer's texture list as SetDynTexList or `Add(lib)` left it
/// (texture ids, `lib << 16 | index`: what `TexListHolds` reads).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharSet {
    pub lib: usize,
    pub phase: i32,
    pub nodes: Vec<usize>,
    pub buffer: Option<usize>,
    pub textures: Vec<u32>,
}

/// A material band (`CMaterial_band`, 0x3C bytes): its `dat` over the constructor's,
/// its `tex_name` resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// The band's bytes as Read leaves them (type 2 and the name's ownership cleared once
    /// resolved; the name's word is the console's pointer, not kept).
    pub dat: [u8; 0x3C],
    /// Its texture, when resolved (`m_tex`; none: the default specular texture at draw).
    pub tex: Option<u32>,
    /// The name's word holds what the data did not resolve (a `dat` pointer with no
    /// `tex_name` key): the game reads through it.
    pub unresolved: bool,
}

impl Material {
    pub fn f(&self, at: usize) -> f32 {
        f32::from_le_bytes(self.dat[at..at + 4].try_into().unwrap())
    }
    pub fn ty(&self) -> i32 {
        i32::from_le_bytes(self.dat[0x14..0x18].try_into().unwrap())
    }
}

/// `CMaterial_band()`: rgb, opacity, intensity, type 0; colour (0, 1, 0, 0); falloff 0.8
/// and its inverse.
fn default_band() -> [u8; 0x3C] {
    let mut b = [0u8; 0x3C];
    b[0x24..0x28].copy_from_slice(&1f32.to_le_bytes());
    b[0x30..0x34].copy_from_slice(&0.8f32.to_le_bytes());
    b[0x34..0x38].copy_from_slice(&(1.0f32 / 0.8f32).to_le_bytes());
    b
}

impl World {
    /// `CWorld::GetTexHandle(id)`'s texture: an id [`Assets::find_texture`] gave.
    pub fn texture<'a>(&self, assets: &'a Assets, id: u32) -> Option<&'a crate::tex::Texture> {
        assets.libs.get((id >> 16) as usize)?.texdata.get((id & 0xFFFF) as usize)
    }
}

/// `CWorld::CWorld`'s global lights: the first direction (0.5, -0.8, 0.5, 1)
/// normalised by `sceVu0Normalize` (w 0), the other two 0; colours 0.8 grey and 0, w
/// 1; the ambient 0.2 grey, w 1.
pub fn default_global_light() -> [f32; 28] {
    let (x, y, z) = (0.5f32, -0.8f32, 0.5f32);
    let mut l = x * x;
    l += y * y;
    l += z * z;
    let q = 1.0f32 / (0.0f32 + l.sqrt());
    let mut g = [0f32; 28];
    g[0..4].copy_from_slice(&[x * q, y * q, z * q, 0.0]);
    g[12..16].copy_from_slice(&[0.8, 0.8, 0.8, 1.0]);
    g[19] = 1.0;
    g[23] = 1.0;
    g[24..28].copy_from_slice(&[0.2, 0.2, 0.2, 1.0]);
    g
}

/// The engine as `main` starts it, and the asset list that outlives a world.
#[derive(Default)]
pub struct Engine {
    pub assets: Assets,
    started: bool,
    loaded: bool,
}

/// `CWorld::CWorld(name)`'s node: `new CNode`'s defaults, type 6.
fn world_node(name: &[u8]) -> Node {
    let mut p = node::default_params();
    p[0x40..0x58].fill(0); // CNode() zeroes the box
    let mut n = Node::new(Kind::World, name.to_vec(), p);
    n.unset = F_MTX_IS_IDENTITY;
    n.set_ty(6);
    n
}

/// A 4x4 product as the port's `sceVu0MulMatrix(out, a, b)` computes it: each row
/// of `b` through `a`, the four terms added in order (f32, no contraction).
pub fn vu0_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0f32; 16];
    for i in 0..4 {
        let (x, y, z, w) = (b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]);
        for c in 0..4 {
            let mut acc = a[c] * x;
            acc += a[4 + c] * y;
            acc += a[8 + c] * z;
            out[4 * i + c] = acc + a[12 + c] * w;
        }
    }
    out
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    /// `COurGame::StartEngine`'s library: the font, kept and not autoloaded.
    fn start(&mut self, files: &mut Files) -> Option<()> {
        if self.started {
            return Some(());
        }
        self.started = true;
        let i = self.assets.lib_ref(files, b"common/assetlib/font")?;
        self.assets.libs[i].autoload = false;
        Some(())
    }

    /// `CAssetMgr::GetLoadedLibRef(name)` after the start-up: a library listed by its name, or one
    /// loaded (the front end's: the menu's design libraries, the soft keyboard's).
    pub fn lib_ref(&mut self, files: &mut Files, name: &[u8]) -> Option<usize> {
        self.start(files)?;
        self.assets.lib_ref(files, name)
    }

    /// `UnloadTheWorld` (a world loaded): every library let go of.
    pub fn unload(&mut self) {
        if self.loaded {
            self.assets = Assets::default();
            self.loaded = false;
        }
    }

    /// `LoadWorld(db)` after the start-up, the last world unloaded first: `None`
    /// where refused, `Some(None)` where the world's .zed does not open.
    pub fn load_world(&mut self, files: &mut Files, db: &str) -> Option<Option<World>> {
        self.start(files)?;
        self.unload();
        let d = db.as_bytes();
        let folder = if d.starts_with(b"mp") {
            format!("/run/mp/{db}")
        } else if d.starts_with(b"m") {
            format!("/run/sp/{db}")
        } else {
            format!("/run/{db}")
        };
        let Some(z) = open_zed(files, &format!("{folder}/{db}.zed"), crate::WORLD_VERSION) else {
            return Some(None);
        };
        self.loaded = true;
        let a = &mut self.assets;
        let mut world = world_node(d);
        // the world's own keys the renderer reads: the global lights, the camera, the LOD bands
        let mut global_light = default_global_light();
        if let Some(k) = z.root.find(b"GlobalLighting")
            && let Fetched::Read(b) = z.fetch_size(k, 0x70)
        {
            for (i, c) in b.as_chunks::<4>().0.iter().enumerate() {
                global_light[i] = f32::from_le_bytes(*c);
            }
        }
        // (lane pplayer8) NightMission: an int, 0 unless read
        let night_mission = matches!(z.root.find(b"NightMission").map(|k| z.fetch_size(k, 4)), Some(Fetched::Read(b)) if b.len() >= 4 && i32::from_le_bytes([b[0], b[1], b[2], b[3]]) != 0);
        // ShadowVector (12 bytes over zero, then CPnt3D::Normalize) and ShadowWeight (0.25)
        let mut shadow_vector = [0f32; 3];
        if let Some(k) = z.root.find(b"ShadowVector")
            && let Fetched::Read(b) = z.fetch_size(k, 12)
        {
            for (i, c) in b.as_chunks::<4>().0.iter().enumerate() {
                shadow_vector[i] = f32::from_le_bytes(*c);
            }
        }
        {
            let v = &mut shadow_vector;
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if len != 0.0 {
                let inv = 1.0 / len;
                v[0] *= inv;
                v[1] *= inv;
                v[2] *= inv;
            }
        }
        let mut shadow_weight = 0.25f32;
        if let Some(k) = z.root.find(b"ShadowWeight")
            && let Fetched::Read(b) = z.fetch_size(k, 4)
        {
            shadow_weight = f32::from_le_bytes(b[0..4].try_into().unwrap());
        }
        let default_material = z.root.find(b"DefaultMaterial").and_then(|k| {
            let b = z.fetch(k)?;
            (!b.is_empty()).then(|| b.iter().take_while(|&&c| c != 0).copied().collect())
        });
        let camera = z
            .root
            .find(b"cameras")
            .and_then(|c| c.find(b"camera"))
            .and_then(|k| match z.fetch_size(k, 0x90) {
                Fetched::Read(b) => Some(Ok(b.try_into().unwrap())),
                Fetched::Unread => Some(Err(())),
                Fetched::Failed => None,
            });
        let lod = match z.root.find(b"LOD_Object") {
            None => Some(vec![]),
            Some(k) if k.size % 0x20 != 0 || k.size < 0 => None,
            Some(k) => match z.fetch_size(k, k.size as usize) {
                Fetched::Read(b) => Some(b.as_chunks::<0x20>().0.to_vec()),
                _ => Some(vec![[0; 0x20]; k.size as usize / 0x20]),
            },
        };

        // the grid's cells
        let mut gp: [u8; 0x14] = [0; 0x14];
        gp[4..8].copy_from_slice(&16i32.to_le_bytes());
        gp[8..12].copy_from_slice(&640f32.to_le_bytes());
        gp[12..16].copy_from_slice(&8i32.to_le_bytes());
        gp[16..20].copy_from_slice(&8i32.to_le_bytes());
        if let Some(k) = z.root.find(b"grid_params")
            && let Fetched::Read(b) = z.fetch_size(k, 0x14)
        {
            gp.copy_from_slice(b);
        }
        let dim = f32::from_le_bytes(gp[8..12].try_into().unwrap());
        let cx = i32::from_le_bytes(gp[12..16].try_into().unwrap());
        let cy = i32::from_le_bytes(gp[16..20].try_into().unwrap());
        if cx.max(0) as i64 * cy.max(0) as i64 >= 8192 {
            return None;
        }
        let wb = crate::grid::bbox_of(&world.params);
        let mut cells = crate::grid::Grid::new([wb[0], wb[1], wb[2]], dim, cx, cy);
        for zi in 0..cy {
            for xi in 0..cx {
                let idx = xi.clamp(0, cx - 1) + zi.clamp(0, cy - 1) * cx;
                let mut p = node::default_params();
                let size = dim - 0.001f32;
                let (px, pz) = (xi as f32 * dim, zi as f32 * dim);
                for (i, v) in [px, 0.0, pz, px + size, 0.0, pz + size].iter().enumerate() {
                    p[0x40 + 4 * i..0x44 + 4 * i].copy_from_slice(&v.to_le_bytes());
                }
                let mut c = Node::new(Kind::Cell, format!("cell{idx:06}").into_bytes(), p);
                c.set_ty(10);
                c.unset = F_MTX_IS_IDENTITY;
                world_add_child(a, &mut world, c)?;
            }
        }

        // the libraries
        if let Some(libs) = z.root.find(b"assetlibs") {
            for k in &libs.children {
                a.lib_ref(files, k.name.as_deref().unwrap_or_default())?;
            }
        }
        // CMaterial_Object::Read (after the libraries: its names resolve against their
        // textures; the default specular texture is the last world's, cleared at unload)
        let mut materials = vec![];
        if let Some(mp) = z.root.find(b"Material_Palette") {
            for sub in &mp.children {
                let mut dat = default_band();
                if let Some(k) = sub.find(b"dat")
                    && let Fetched::Read(b) = z.fetch_size(k, 0x3C)
                {
                    dat.copy_from_slice(b);
                }
                let mut name: Option<Vec<u8>> = None;
                if let Some(k) = sub.find(b"tex_name")
                    && k.size > 0
                    && let Fetched::Read(b) = z.fetch_size(k, k.size as usize)
                {
                    name = Some(b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())].to_vec());
                }
                let word = u32::from_le_bytes(dat[0x38..0x3C].try_into().unwrap());
                let mut m = Material {
                    dat,
                    tex: None,
                    unresolved: false,
                };
                if m.dat[0x1C] & 1 != 0 {
                    match &name {
                        Some(n) => m.tex = a.find_texture(n),
                        None if word != 0 => m.unresolved = true,
                        None => {}
                    }
                    m.dat[0x14..0x18].copy_from_slice(&2i32.to_le_bytes());
                    m.dat[0x1C] &= !1;
                } else if m.ty() == 2 {
                    m.unresolved = word != 0; // m_tex the disc's word
                }
                materials.push(m);
            }
        }
        // CScrollingTexture_Object::Read: the scrolling textures' bands (model, node, du, dv)
        let mut scroll_bands: Vec<(Vec<u8>, Vec<u8>, f32, f32)> = vec![];
        if let Some(k) = z.root.find(b"TextureScroll_Object")
            && let Fetched::Read(b) = z.fetch_size(k, k.size as usize)
        {
            let cstr = |s: &[u8]| s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())].to_vec();
            for r in b.chunks_exact(0x208) {
                let f = |o: usize| f32::from_le_bytes(r[o..o + 4].try_into().unwrap());
                scroll_bands.push((cstr(&r[..0x100]), cstr(&r[0x100..0x200]), f(0x200), f(0x204)));
            }
        }
        // the lights, then the world's tree
        for list in [&b"light_list"[..], b"world_tree"] {
            if let Some(l) = z.root.find(list) {
                for k in &l.children {
                    let mut mk = Maker { assets: a };
                    if let Some(n) = node::read_node(&z, k, &mut mk)? {
                        world_add_child(a, &mut world, n)?;
                    }
                }
            }
        }
        // ReadClutter's models (not for the UI's world)
        if db != "ui"
            && let Some(cz) = files.open(&format!("{folder}/clutter.zar")).and_then(|b| Zar::open(&b, 0, 1))
            && let Some(vk) = cz.root.find(b"Clutter_ZAR_Version")
            && let Fetched::Read(b) = cz.fetch_size(vk, 4)
            && i32::from_le_bytes(b.try_into().unwrap()) == 4
            && let Some(root) = cz.root.find(b"Clutter")
        {
            for k in &root.children {
                let name = k.name.as_deref().unwrap_or_default();
                if name == b"NULL" {
                    continue;
                }
                if let Some((l, m)) = a.find_model(name) {
                    // SetApplyClutterFlag(true): clutter, and dynamically lit, the whole tree
                    a.libs[l].models[m]
                        .node
                        .walk_mut(&mut |n| n.set_flags(n.flags() | F_CLUTTER | F_DYNAMIC_LIGHT));
                }
            }
            // the props, each handed to the cells its box covers
            let libs = &mut a.libs;
            let find = |name: &[u8]| {
                libs.iter().enumerate().find_map(|(l, lib)| {
                    lib.models
                        .iter()
                        .position(|m| m.node.name.eq_ignore_ascii_case(name))
                        .map(|m| (l, m))
                })
            };
            let mut found = vec![];
            for k in &root.children {
                found.push(find(k.name.as_deref().unwrap_or_default()));
            }
            let mut i = 0;
            cells.read_clutter(&cz, root, |_| {
                let r = found[i].map(|(l, m)| ((l, m), &mut libs[l].models[m].node as *mut Node));
                i += 1;
                r
            })?;
        }

        // LoadWorld: the hookups, library by library
        let mut mdls: Vec<Mdl> = vec![];
        let mut loaded = true;
        let mut serials = HashMap::new();
        for (l, lib) in a.libs.iter().enumerate() {
            for (m, model) in lib.models.iter().enumerate() {
                index_serials(&model.node, &Root::Lib(l, m), &mut vec![], &mut serials);
            }
        }
        for (i, n) in a.leaked.iter().enumerate() {
            index_serials(n, &Root::Leaked(i), &mut vec![], &mut serials);
        }
        index_serials(&world, &Root::World, &mut vec![], &mut serials);
        for l in 0..a.libs.len() {
            if !a.libs[l].autoload {
                continue;
            }
            let name = a.libs[l].name.clone();
            let folder = String::from_utf8_lossy(&asset_lib_folder(&name)).into_owned();
            let mut worldmodel = None;
            let mdl = files.open(&lib_file(&name, "_mdl")).and_then(|b| Zar::open(&b, -1, 1));
            loaded = mdl.is_some();
            let mut mdl = mdl.map(Mdl::new);
            for m in 0..a.libs[l].models.len() {
                if a.libs[l].models[m].node.name == b"worldmodel" {
                    worldmodel = Some(m);
                } else if let Some(z) = mdl.as_mut() {
                    z.id = mdls.len();
                    hookup(a, z, l, m, &mut world, &serials)?;
                }
            }
            if let Some(z) = mdl {
                mdls.push(z);
            }
            if let Some(m) = worldmodel {
                let worl = files.open(&format!("run/{folder}/worl_mdl.zed")).and_then(|b| Zar::open(&b, -1, 1));
                loaded = worl.is_some();
                if let Some(mut z) = worl.map(Mdl::new) {
                    z.id = mdls.len();
                    hookup(a, &mut z, l, m, &mut world, &serials)?;
                    mdls.push(z);
                }
            }
        }

        // the bands' effects (LoadWorld, its models loaded): the band's model's node, each
        // instance of the model starting it again (Add finds the visual's: the same effect); with
        // no such node, the world model's
        let mut texfx = crate::texfx::Manager::default();
        for (model, node, du, dv) in &scroll_bands {
            let at = a.find_model(model);
            let n = at.and_then(|(l, m)| crate::texfx::find_node(&a.libs[l].models[m].node, node));
            match (n, at) {
                (Some(n), Some((l, m))) => {
                    for _ in 0..a.libs[l].models[m].list.len() {
                        texfx.scroll_node(n, *du, *dv, true, -1);
                    }
                }
                _ => {
                    if let Some((l, m)) = a.find_model(b"worldmodel")
                        && let Some(f) = crate::texfx::find_node(&a.libs[l].models[m].node, node)
                    {
                        texfx.scroll_node(f, *du, *dv, true, -1);
                    }
                }
            }
        }

        // DismemberWorldModel: its children the world's, the model deleted
        let mut dismembered = world.children.len();
        if let Some((l, m)) = a.find_model(b"worldmodel") {
            let wm = a.libs[l].models.remove(m);
            world.children.extend(wm.node.children);
        }
        // m_numNoFarClipNodes: the tree's nodes with visuals, neither landmarks nor clipped
        let mut no_far = 0u32;
        world.walk(&mut |n: &Node| {
            if n.flags() & F_HAS_VISUALS != 0 && n.flags() & F_LANDMARK == 0 && n.flags() & (1 << 31) == 0 {
                no_far += 1;
            }
        });

        // GenerateLandmarkList
        let mut found: Vec<Vec<usize>> = vec![];
        let identity: [f32; 16] = std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 });
        landmarks_search(&mut world, &identity, &mut vec![], &mut found, 0)?;
        // a landmark that stays (bump-mapped) still had SetMatrix: a world child is moved in the
        // grid (UpdateGrid), to the front of its cells, in the search's order
        let mut moved: Vec<usize> = found
            .iter()
            .filter(|p| p.len() == 1)
            .map(|p| p[0])
            .filter(|&i| world.children[i].flags() & F_BUMPMAP != 0)
            .collect();
        let mut removed_direct: Vec<usize> = vec![];
        let mut landmarks = vec![];
        for path in found.iter().rev() {
            let n = at_path(&mut world, path);
            if n.flags() & F_LANDMARK != 0 && n.flags() & F_BUMPMAP == 0 {
                let (last, up) = path.split_last().unwrap();
                if up.is_empty() {
                    removed_direct.push(*last);
                    if *last < dismembered {
                        dismembered -= 1;
                    }
                }
                landmarks.push(at_path(&mut world, up).children.remove(*last));
            }
        }
        landmarks.reverse();

        // the grid's atoms: each remaining child as AddChild / DismemberWorldModel inserted it
        let world_box = crate::grid::bbox_of(&world.params);
        for (i, c) in world.children.iter().enumerate() {
            if c.ty() == 10 {
                continue;
            }
            let bbox = if c.flags() & (1 << 30) != 0 {
                if i < dismembered {
                    return None; // inserted before its parent is the world
                }
                world_box
            } else {
                c.bbox()
            };
            cells.insert(i, &c.matrix(), &bbox);
        }
        for m in moved.iter_mut() {
            *m -= removed_direct.iter().filter(|&&r| r < *m).count();
        }
        for &i in &moved {
            let c = &world.children[i];
            let bbox = if c.flags() & (1 << 30) != 0 { world_box } else { c.bbox() };
            cells.remove(i);
            cells.insert(i, &c.matrix(), &bbox);
        }

        // InheritRegionMasks(0, 0)
        inherit_region_masks(&mut world, 0, 0);

        // UpdateShadowCasters: each caster switched off (its first visual's first texture read)
        let mut refused = false;
        let mut off = |n: &mut Node| {
            if n.caster {
                match n.visuals.first() {
                    Some(v) if !v.borrow().textures.is_empty() => n.set_flags(n.flags() & !node::F_ACTIVE),
                    _ => refused = true,
                }
            }
        };
        world.walk_mut(&mut off);
        for n in landmarks.iter_mut() {
            n.walk_mut(&mut off);
        }
        for lib in a.libs.iter_mut() {
            for m in lib.models.iter_mut() {
                m.node.walk_mut(&mut off);
            }
        }
        for n in a.leaked.iter_mut() {
            n.walk_mut(&mut off);
        }
        if refused {
            return None;
        }
        // LoadWorld's map textures: the specular one
        let mut spec_map_texture = None;
        for (l, lib) in a.libs.iter().enumerate() {
            let font = lib.name.windows(4).any(|w| w == b"font");
            if font || !lib.autoload {
                continue;
            }
            for (t, name) in lib.textures.iter().enumerate() {
                let has = |s: &[u8]| name.windows(s.len()).any(|w| w == s);
                if has(b"map") && has(b"specular_map") {
                    spec_map_texture = Some((l as u32) << 16 | t as u32);
                }
            }
        }
        Some(Some(World {
            loaded,
            tree: world,
            landmarks,
            mdls,
            texfx,
            camera,
            global_light,
            lod,
            materials,
            spec_map_texture,
            grid: (dim, cx, cy),
            cells,
            no_far_clip: no_far,
            clones: HashMap::new(),
            char_sets: vec![],
            shadows: 0,
            render_maps: vec![],
            shadow_vector,
            night_mission,
            shadow_weight,
            default_material,
        }))
    }
}

/// `CWorld::AddChild(child)`: a shadow caster noted; a common character made
/// dynamic (all of it), a character with a bump map, and given the common set's
/// textures (which needs a library of that phase).
fn world_add_child(a: &Assets, world: &mut Node, mut c: Node) -> Option<()> {
    if c.flags() & F_SHADOW != 0 {
        c.caster = true;
    }
    if c.flags() & F_CHAR_COMMON != 0 {
        a.find_lib_phase(CHARSETCOMMON)?;
        c.walk_mut(&mut |n| n.set_flags(n.flags() | F_DYNAMIC_MOTION | F_DYNAMIC_LIGHT));
        c.character = true;
        c.set_flags(c.flags() | F_BUMPMAP);
    }
    world.children.push(c);
    Some(())
}

/// `hookupVisuals(archive, model)` for a library's model, then what it gave each
/// instance's counterpart (its view, lit) written into the instance where it is.
fn hookup(a: &mut Assets, z: &mut Mdl, l: usize, m: usize, world: &mut Node, serials: &HashMap<u32, (Root, Vec<usize>)>) -> Option<()> {
    let (list, force) = (a.libs[l].models[m].list.clone(), a.libs[l].models[m].force);
    let mut node = std::mem::replace(&mut a.libs[l].models[m].node, Node::new(Kind::Node, vec![], [0; PARAMS]));
    let r = z.hookup(&mut node, list.len(), force, &*a);
    a.libs[l].models[m].node = node;
    let views: Vec<InstanceView> = r?;
    for iv in views {
        let (root, path) = serials.get(list.get(iv.instance)?)?;
        let tree = match root {
            Root::Lib(l, m) => &mut a.libs[*l].models[*m].node,
            Root::Leaked(i) => &mut a.leaked[*i],
            Root::World => &mut *world,
        };
        let inst = at_path(tree, path);
        let target = if inst.find_child_mut(&iv.node).is_some() {
            inst.find_child_mut(&iv.node).unwrap()
        } else {
            inst
        };
        target.vid = iv.vid;
        if iv.lit {
            target.set_flags(target.flags() | F_DYNAMIC_LIGHT);
        }
    }
    Some(())
}

/// `LandmarkList_Search`: the stack multiplied by each node's matrix; a node with
/// visuals that is a landmark given its world matrix and listed (preorder paths).
fn landmarks_search(n: &mut Node, parent: &[f32; 16], path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>, depth: usize) -> Option<()> {
    if depth >= 63 {
        return None; // CStack's 64 matrices
    }
    let top = vu0_mul(parent, &n.matrix());
    if n.flags() & F_HAS_VISUALS != 0 && n.flags() & F_LANDMARK != 0 {
        n.set_matrix(&top);
        out.push(path.clone());
    }
    for i in 0..n.children.len() {
        path.push(i);
        landmarks_search(&mut n.children[i], &top, path, out, depth + 1)?;
        path.pop();
    }
    Some(())
}

/// `CNode::InheritRegionMasks(regions, lights)`.
fn inherit_region_masks(n: &mut Node, regions: u32, lights: u32) {
    if n.ty() == 10 {
        return;
    }
    let lights = lights | n.region_mask;
    let shift = n.flags() >> 13 & 0x1F;
    let regions = regions | 1u32 << shift;
    n.region_mask = if n.ty() == 8 { lights } else { regions };
    for c in n.children.iter_mut() {
        inherit_region_masks(c, regions, lights);
    }
}

/// `CTexManager::doSetupBuffers`' `boundaries.x`, as a mission's load reads it: dyntex.rdr out of
/// the map's reader archive, which `UpdateMissionArchive` registers before LoadWorld
/// (`CRdrArchive::AddArchive("readerm.zar", "run/mp/<db>")`, "run/sp/" for a database starting
/// "m" but not "mp"; `zrdr_read` -> `CRdrArchive::FindRdr` -> the archive's root key by the
/// file's name, `CRdrFile::Load`), `zrdr_findPNT2D` (two reals). `None` where the game keeps the
/// constructor's fractions: no archive, no such file, no `boundaries` pair. (The game's list holds
/// the archives registered before -- the front end's readerc/readerx -- searched first; none
/// carries a dyntex.rdr on the disc.)
pub fn dyntex_boundary(files: &mut Files, db: &str) -> Option<f32> {
    let db = db.to_ascii_lowercase();
    let dir = if db.starts_with("mp") {
        "mp/"
    } else if db.starts_with('m') {
        "sp/"
    } else {
        ""
    };
    let z = Zar::open(&files.open(&format!("run/{dir}{db}/readerm.zar"))?, 0, 1)?;
    let k = z.root.find(b"dyntex.rdr")?;
    let rdr = crate::rdr::create(z.fetch(k)?)?;
    let mut b = [0f32; 2];
    crate::rdr::find_real(&rdr, b"boundaries", &mut b).then_some(b[0])
}

impl Assets {
    /// `CNode::CreateInstance(GetModel(name), 0, 0)` by the model's place: the copy, listed on
    /// its model (and the nested instances on theirs), as a reader's instance is.
    pub fn instance_of(&mut self, at: (usize, usize)) -> Option<Node> {
        let mut regs = vec![];
        let n = create_instance(self, at, &mut regs).ok()?;
        self.serial += regs.len() as u32;
        for (l, m, serial) in regs {
            self.libs[l].models[m].list.push(serial);
        }
        Some(n)
    }
}
