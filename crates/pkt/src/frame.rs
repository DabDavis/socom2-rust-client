//! A frame's per-visual VU packets as oracle op 15 draws them: `CPipe::RenderWorld`'s
//! prelude, each atom through `RenderAtom` / `PrepareAtom` / `RenderNode` /
//! `RenderVisual` (zrender/zrndr_pipe.cpp), then the translucent visuals as
//! `CAlpha::Render` draws them -- and under each drawn visual the engine's own packet
//! builders (znode/vis_vu.cpp): `NodeSetup`, the lights' packet `0x3B6B20` with its
//! header `0x3B6870`, `CVisual::Render` / `VuUpdate`, `GetChainData`, `VuObjectSetup`,
//! `VuExecuteState0`, `VuBatchProgram`, `VuMapPasses` / `VuDetailMap`,
//! `SaveTextureSelect`, `CopyTextureSelect`, `SprSend`, in the scratchpad ([`crate::spr`]).
//!
//! Op 15's own limits, which this follows: no light maps or shadow casters (their lists
//! empty), meshes (an atom or a child) and the grid's cells not walked, the LOD filter off.
//!
//! **Refused** ([`Rec::Refused`], the frame ends there): where the game reads what the
//! data does not describe -- a local light whose `diffuse` key is missing (CLight::Read's
//! stack leftovers), a material index past the table or a specular band whose texture word
//! was never resolved, a view index past the views or a view with no buffer (`m_lodMesh[vid]`
//! read past the vector or null), detail layers unread or past their block, a detail entry
//! or specular map with no texture (null), the saved selects' 32 quadwords overrun, a mesh
//! visual on a plain node. None of these occurs on the disc.
//!
//! **Not known** ([`Word::Unknown`]): none since the port zeroes `func_00307700`'s unset `up`
//! lanes (decomp e0e9b4c7); VuSpecularSetup's frame is computed.

use crate::camera::Camera;
use crate::spr::{Ptr, Q, Spr, Word, q, qf};
use crate::vu0::{self, Clip, M44};
use gamez::node::{Details, Node, Visual};
use gamez::vis::Mdl;
use gamez::world::{Assets, World};
use std::collections::HashMap;

mod chars;
pub mod clutter;
pub mod particles;
pub mod shadow;
mod walk;
pub use particles::{FogProgram, PElem};
pub use walk::{AlphaTex, TexCmd, WorldFrame};

/// OVL1's `zon_writeon_dmaref` and `zon_writeoff_dmaref` point at these two-quadword packets
/// (r0001 image addresses; the client reads their quadwords out of the image).
pub const ZON_WRITEON: u32 = 0x003E_1180;
pub const ZON_WRITEOFF: u32 = 0x003E_1140;

const F_ACTIVE: u32 = 1;
const F_DYN_MOTION: u32 = 1 << 1;
const F_DYN_LIGHT: u32 = 1 << 2;
const F_FOG: u32 = 1 << 6;
const F_FACADE: u32 = 3 << 8;
const F_BUMPMAP: u32 = 1 << 11;
const F_HAS_VISUALS: u32 = 1 << 23;
const F_HAS_MESH: u32 = 1 << 24;
const F_CLUTTER: u32 = 1 << 28;
const F_PARENT_BBOX: u32 = 1 << 30;
const F_APPLY_CLIP: u32 = 1 << 31;

/// The VIF codes, tags and constants the builders write.
const STCYCL: u32 = 0x0100_0101;
const FLUSHA: u32 = 0x1500_0000;
const DEFAULT_BLEND: u64 = 0x4000_0000_0000_0000;
/// `NoAltFogBottomV`, `NoAltFogVectorV`.
const NO_ALT_FOG: [[f32; 4]; 2] = [[0.0, -100_000_000.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0]];

/// Op 15's records, as the oracle sends them (`modules/oracle.cpp`).
#[derive(Clone, Debug, PartialEq)]
pub enum Rec {
    Atom {
        atom: i32,
        /// -1: not drawn (no visuals, faint, its region unseen).
        fog: i32,
        fov_mask: u32,
        /// 0 walked, 5 a mesh (not walked).
        status: i32,
    },
    Node {
        atom: i32,
        depth: i32,
        name: Vec<u8>,
        /// 0 drawn, 1 inactive/no visuals/region, 2 faint, 3 culled, 4 bump-mapped, 5 a mesh child.
        status: i32,
        fov: i32,
        clip: u32,
        matrix: M44,
        opacity: f32,
    },
    Visual {
        index: i32,
        /// 0 its LOD band rejects it, 1 drawn, 2 kept for the alpha pass, 3 too faint.
        state: u32,
        fog: bool,
        range: f32,
        detail: bool,
        setup: Option<Setup>,
        kicks: Vec<Vec<Q>>,
    },
    Alpha {
        atom: i32,
        node: Vec<u8>,
        index: i32,
        fog: bool,
        lighting: bool,
        vid: i32,
        matrix: M44,
        w2m: M44,
        local_lights: bool,
        setup: Vec<Vec<Q>>,
        kicks: Vec<Vec<Q>>,
    },
    /// Where this side stops: why.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub w2m: M44,
    pub lighting: bool,
    pub light_scale: f32,
    pub local_lights: bool,
    pub kicks: Vec<Vec<Q>>,
}

/// The statics the builders read and write (vis_vu.cpp's `data_` placeholders by address).
#[derive(Clone, Debug)]
pub struct Statics {
    pub m2w: M44,
    pub w2m: M44,
    pub lighting: bool,
    pub global_light_scale: f32,
    pub apply_local_lights: bool,
    pub fog_enable: bool,
    /// 0x4B4A58: the landmark flag.
    pub landmark: bool,
    /// 0x4B4A60: the shadow pass's flag.
    pub shadow_pass: bool,
    /// 0x4B4A68: the tint switch; 0x4B4A70 the far tints' fade.
    pub tint: bool,
    pub tint_fade: bool,
    pub lens: [f32; 4],
    pub light_tint: [[f32; 4]; 4],
    pub add_color: [f32; 3],
    pub custom_light: i32,
    /// 0x3E1480: the ambient light scale.
    pub ambient: f32,
    /// 0x4B4E58: the clip word.
    pub clip_word: u32,
    /// 0x4B4EB0: the packets' flavour (the FOV verdict 0x3B6B20 is given).
    pub flavour: u32,
    /// 0x4B4A90: the light scale 0x3B6B20 keeps.
    pub light_scale_hdr: f32,
    pub range_sq: f32,
    pub apply_detail: bool,
    pub apply_multipass: bool,
    /// 0x4B4E18: the shadow maps' count VuUpdate took.
    pub shadows: usize,
    pub local_light_cnt: i32,
    /// `localLightBuf`: two quadwords a light.
    pub local_buf: Vec<[f32; 4]>,
    /// 0x4B4AC8 (a position in the view's archive), 0x4B4AD0, 0x4B4EC0, 0x4B4EC8, 0x4B4ED0, 0x4B4ED8.
    pub chain: usize,
    pub chain_qwc: u32,
    pub sub: Option<usize>,
    pub sub_qwc: u32,
    pub sub_ofs: u32,
    pub details_draw: bool,
    /// 0x4B4AE8, 0x4B4AF0, 0x4B4AD8, 0x4B4AE0 (scratchpad quadwords).
    pub room_end: u32,
    pub ctx: u32,
    pub cursor_q: u32,
    pub head: u32,
    /// data_004B4610 and its cursor 0x3E1440.
    pub saved: Vec<Q>,
    pub saved_n: usize,
    pub vids: Vec<i32>,
}

impl Default for Statics {
    fn default() -> Self {
        Statics {
            m2w: vu0::IDENTITY,
            w2m: vu0::IDENTITY,
            lighting: false,
            global_light_scale: 1.0,
            apply_local_lights: false,
            fog_enable: false,
            landmark: false,
            shadow_pass: false,
            tint: false,
            tint_fade: false,
            lens: [1.0, 1.0, 1.0, 0.5],
            light_tint: [[0.33, 0.33, 0.33, 0.0]; 4],
            add_color: [0.0; 3],
            custom_light: -1,
            ambient: 1.0,
            clip_word: 0,
            flavour: 0,
            light_scale_hdr: 0.0,
            range_sq: 0.0,
            apply_detail: false,
            apply_multipass: true,
            shadows: 0,
            local_light_cnt: 0,
            local_buf: vec![],
            chain: 0,
            chain_qwc: 0,
            sub: None,
            sub_qwc: 0,
            sub_ofs: 0,
            details_draw: false,
            room_end: 0,
            ctx: 0,
            cursor_q: 0,
            head: 0,
            saved: vec![q([0; 4]); 32],
            saved_n: 0,
            vids: vec![],
        }
    }
}

type R<T> = Result<T, String>;

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// A detail layer (`tag_DETAIL_PARAMS`) and its entries.
#[derive(Clone, Debug)]
struct Layer {
    range_sq: f32,
    count8: u32,
    a: u32,
    /// (texture, select halfword, the float at the command's 0x70)
    entries: Vec<(Option<u32>, u16, f32)>,
}

fn layers(v: &Visual) -> R<Vec<Layer>> {
    let (count, block) = match &v.details {
        Details::None => return Ok(vec![]),
        Details::Unread => return Err("detail layers the game left unread (malloc's memory)".into()),
        Details::Read { count, block } => (*count as usize, block),
    };
    let bad = || "a detail layer past its block".to_string();
    let mut out = vec![];
    let mut at = 16 * count;
    let mut k = 0;
    for l in 0..count {
        let n = u16_at(block, 16 * l + 4).ok_or_else(bad)? as usize;
        let mut entries = vec![];
        for _ in 0..n {
            let tex = if v.detail_tex.is_empty() {
                None
            } else {
                *v.detail_tex.get(k).ok_or_else(bad)?
            };
            entries.push((tex, u16_at(block, at + 4).ok_or_else(bad)?, f32_at(block, at + 8).ok_or_else(bad)?));
            at += 12;
            k += 1;
        }
        out.push(Layer {
            range_sq: f32_at(block, 16 * l).ok_or_else(bad)?,
            count8: u16_at(block, 16 * l + 8).ok_or_else(bad)? as u32,
            a: u16_at(block, 16 * l + 10).ok_or_else(bad)? as u32,
            entries,
        });
    }
    if count > 0 && v.detail_tex.is_empty() {
        return Err("detail layers SetBuffer never resolved (their first m_6 set on the disc)".into());
    }
    Ok(out)
}

/// A visual's head fields (`tag_VISUAL_HEAD` from `vparams`, or the constructor's).
struct Head {
    flags: u32,
    utype: u8,
    lod: u8,
    material: u8,
    centroid: [f32; 3],
    /// `m_1c`: -2 with flag bit 10, else 3.
    w1c: i32,
}

fn head_of(v: &Visual) -> Head {
    let (lod, material, centroid) = match &v.vparams {
        Some(p) => (
            p[5],
            p[7],
            [f32_at(p, 0xC).unwrap(), f32_at(p, 0x10).unwrap(), f32_at(p, 0x14).unwrap()],
        ),
        None => (0, 0, [0.0; 3]),
    };
    Head {
        flags: v.flags,
        utype: v.ty as u8,
        lod,
        material,
        centroid,
        w1c: if v.flags & (1 << 10) != 0 { -2 } else { 3 },
    }
}

/// A translucent visual kept for the alpha pass (`CAlpha::Add`'s record).
struct Kept {
    m: M44,
    atom: Node,
    node: Node,
    vis: gamez::node::VisRef,
    vis_index: i32,
    atom_index: i32,
    fov: u32,
    add_color: [f32; 3],
    light_scale: f32,
    opacity: f32,
    lighting: bool,
    fog: bool,
    vid: i32,
    bbox: [f32; 6],
    /// `CAlpha::Add`'s range (`m_40`): the centroid's scaled range, or 1e8 for an always-last
    /// visual (flag 0x40000).
    range: f32,
}

/// The frame: the world, its camera, the scratchpad, the statics.
pub struct Frame<'a> {
    pub world: &'a World,
    pub assets: &'a Assets,
    pub cam: Camera,
    pub spr: Spr,
    pub clip: Clip,
    pub st: Statics,
    pub recs: Vec<Rec>,
    stack: Vec<M44>,
    opacity: Vec<f32>,
    atom_flags: u32,
    atom_index: i32,
    do_fog: bool,
    first_vis: bool,
    cull: bool,
    alpha: Vec<Kept>,
    grid: Option<LightGrid>,
    /// The node being drawn's box (`GetBBox`: its parent's when it borrows it).
    cur_bbox: [f32; 6],
    /// The selects as the texture manager left them (None: as Read left them, op 15's).
    pub selects: Option<&'a Selects>,
    /// RenderWorld's whole frame (op 17, [`Frame::render_world`]): every kick kept in order,
    /// the zVid_ZTestOnWriteSet packets too, the walk traced.
    world_mode: bool,
    all: Vec<Vec<Q>>,
    trace: Vec<(u8, usize, Option<Vec<u8>>)>,
    /// The nodes RenderVisual counted a visual of (past its LOD band): `m_frameRendered` set
    /// (CNode::Rendered, the water ripples' MarkNodes), by name in walk order.
    pub rendered: Vec<Vec<u8>>,
    /// The next RenderNode's own opacity (a clutter prop's fade, `m_Opacity` lowered for its
    /// draw); the atom's (`m_node->m_Opacity`, 0x3B6B20's scale).
    node_opacity: Option<f32>,
    atom_opacity: f32,
    /// The alpha pass's draw list (`CAlpha::Insert`'s order): indices into `alpha`.
    draw_list: Vec<usize>,
    /// The particle buffer Particle::Render filled (tick state: the caller's, from the record),
    /// in buffer order; the sorted order (`bufferPtr`), the cursor (`pParticleBuf`, as an index
    /// + 1) and `m_lastTexture`.
    pub particles: Vec<PElem>,
    /// The world's `CClutterAnimManager` (lane M8): the effectors, the props' animations and
    /// their rotations -- handed in and taken back by the caller, as the particles are.
    pub clutter: clutter::Manager,
    porder: Vec<usize>,
    pcursor: usize,
    plast: Option<u32>,
    /// The character sets' visible counts as the port's TestFOV left them (`[ms] V`, by set),
    /// where they settle each node's in-view bit: none or all of the active nodes.
    pub set_visible: Option<Vec<i32>>,
    /// VU0's altitude-fog program for the particles (`vcallms 0x0`).
    pub fog_prog: Option<Box<dyn FogProgram + Send>>,
    last_insert: usize,
    first_alpha_add: bool,
    /// `CPipe::m_drawCharacters`: off for the grid's walk, where a bump-mapped node is only marked
    /// in view (`m_socom2_a1` bit 4); on for the character sets, the delayed nodes, the alpha pass.
    pub draw_chars: bool,
    /// `CPipe::m_doUI` (0x714; CMenuState::Init sets it, UnInit clears it): RenderVisual draws a
    /// translucent visual at once instead of adding it to the alpha pass.
    pub do_ui: bool,
    /// Each SEAL's in-view bit (`m_socom2_a1` bit 4, by world child), as the last frame left it.
    pub in_view: HashMap<usize, bool>,
    /// Each cloned mesh's palette matrices (`m_palette`, by world child and index) as they stand:
    /// RenderMesh rewrites those it reaches; `None` for one not known here.
    pub palettes: crate::vif::Palettes,
    /// Each cloned mesh's level of detail in use (`m_lodMesh[0]`, by world child): SetLOD's.
    pub lods: HashMap<usize, usize>,
    /// `m_DelayedNodes` up to `m_delayedNodeNum`.
    delayed: Vec<chars::Delayed<'a>>,
    /// The world child `RenderAtom` is drawing (`m_node`), when it is one.
    atom_child: Option<usize>,
    /// The cloned mesh a mesh visual draws (RenderMesh's own: by its world child).
    mesh_child: Option<usize>,
    /// `AddAlphaTextures`' adds to the alpha pass's list (a translucent delayed node's visuals):
    /// each with the count of kept visuals before it, for the list's order.
    alpha_extra: Vec<(usize, Vec<u32>)>,
    /// `CVisual::m_applyShadow`: whether BuildLightMapList lists a shadow.
    apply_shadow: bool,
    /// `CVisual::m_shadowMapList`: the render maps (by index) the last BuildLightMapList listed.
    shadow_list: Vec<usize>,
    /// Each render map as this frame's shadow pass left it.
    pub maps: Vec<shadow::MapFrame>,
    /// VuShadowMap's passes written this frame (a visual's, per map).
    pub shadow_maps: u32,
}

/// The texture's select block: head (word 3 the ver2 bit), its selects (the first's word
/// 3 the texture), the end tag.
fn tex_block(assets: &Assets, world: &World, tex: u32, selects: Option<&Selects>) -> Option<Vec<Q>> {
    if tex == gamez::world::SHADOW_TEX {
        let mut v = vec![q([0, 0, 0, 2])];
        for (i, s) in gamez::world::shadow_select().iter().enumerate() {
            let mut w = q(*s);
            if i == 0 {
                w[3] = Word::P(Ptr::TexThis(tex));
            }
            v.push(w);
        }
        v.push(q([FLUSHA, 0, 0, 0]));
        return Some(v);
    }
    let t = world.texture(assets, tex)?;
    let n = t.select_qwc as usize;
    let select = selects.and_then(|m| m.get(&tex)).unwrap_or(&t.select);
    let mut v = vec![q([0, 0, 0, 2])];
    for i in 0..n {
        let b = select.get(16 * i..16 * i + 16)?;
        let mut w: Q = std::array::from_fn(|k| Word::V(u32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())));
        if i == 0 {
            w[3] = Word::P(Ptr::TexThis(tex));
        }
        v.push(w);
    }
    v.push(q([FLUSHA, 0, 0, 0]));
    Some(v)
}

/// Texture selects as the texture manager rewrote them (`CTexture::UpdateTextureSelect`: TEX0's
/// TBP0/CBP and the MIPTBP registers at the texture's place this frame), by texture id
/// (`lib << 16 | index`); a texture not in it sends the select as Read left it (what op 15 sends:
/// no FIFO signal runs in its prelude).
pub type Selects = std::collections::HashMap<u32, Vec<u8>>;

/// [`tex_block`] for the VIF walk.
pub fn tex_block_pub(assets: &Assets, world: &World, tex: u32, selects: Option<&Selects>) -> Option<Vec<Q>> {
    tex_block(assets, world, tex, selects)
}

/// A quadword of an archive's data as the port's memory holds it: a select resolved to a
/// texture its `m_dmaRefVu` (kind 5, one shorter where the hookup shortened it), a
/// relocated word the block's address plus it, a copied blend list's word its copy.
pub fn mdl_q(world: &World, assets: &Assets, mdl: &Mdl, pos: usize) -> Option<Q> {
    let b = mdl.data.get(pos..pos + 16)?;
    let mut w: Q = std::array::from_fn(|k| Word::V(u32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())));
    if let Some(&tex) = mdl.textured.get(&pos) {
        let n = world.texture(assets, tex)?.select_qwc as u32;
        let qwc = (n + 2).wrapping_add(u16::from_le_bytes([b[0], b[1]]) as u32) & 0xFFFF;
        return Some([
            Word::V(qwc | 0x3000_0000 | 5 << 16),
            Word::P(Ptr::TexBlock { tex, off: 0 }),
            Word::V(STCYCL),
            Word::V(((n + 1) << 16) | 0x6C00_8000),
        ]);
    }
    for (k, wk) in w.iter_mut().enumerate() {
        if let Some(&block) = mdl.relocated.get(&(pos + 4 * k)) {
            let v = wk.bits() as usize;
            *wk = Word::P(Ptr::Mdl {
                mdl: mdl.id as u16,
                pos: (block + v) as u32,
            });
        }
    }
    if mdl.blends.contains_key(&pos) {
        w[1] = Word::P(Ptr::Blend {
            mdl: mdl.id as u16,
            pos: pos as u32,
        });
    }
    Some(w)
}

/// The camera a frame draws with ([`Frame::new`]'s): the world's parameters loaded over the defaults, the matrix, the
/// FOV (given; or, negative, the live camera's own half angles), `Update`, the regions. (lane n49) Also what the
/// player's aim assist reads between renders (GetScreenPos's mtxWorldToScreen is the last Update's).
pub fn frame_camera(world: &World, matrix: &M44, hfov: f32, regions: u32) -> R<Camera> {
    let mut cam = Camera::new();
    match &world.camera {
        Some(Ok(p)) => cam.load(p),
        Some(Err(())) => return Err("a camera key shorter than its 0x90 bytes".into()),
        None => return Err("no cameras key: the camera's scrZ is the constructor's unwritten clip volume".into()),
    }
    cam.matrix = *matrix;
    if hfov > 0.0 {
        cam.set_horizontal_fov(hfov);
        cam.set_vertical_fov(hfov);
    } else if hfov < 0.0 {
        // a live camera's state (a mission's: its parameters as the frame left them): its own
        // half angles, through SetHalfHorizontalFOVRadians / SetHalfVerticalFOVRadians
        let h = match &world.camera {
            Some(Ok(p)) => f32::from_le_bytes(p[4 * crate::camera::p::HFOV..4 * crate::camera::p::HFOV + 4].try_into().unwrap()),
            _ => cam.p[crate::camera::p::HFOV],
        };
        cam.set_half_horizontal_fov_radians(h, true);
        cam.set_half_vertical_fov_radians(h, true);
    }
    cam.update();
    cam.set_camera_regions(regions);
    Ok(cam)
}

impl<'a> Frame<'a> {
    /// The camera as op 15 places it: the world's parameters loaded over the defaults,
    /// the matrix, the horizontal FOV when given, `Update`.
    pub fn new(world: &'a World, assets: &'a Assets, matrix: &M44, hfov: f32, regions: u32) -> R<Frame<'a>> {
        let cam = frame_camera(world, matrix, hfov, regions)?;
        Ok(Frame {
            world,
            assets,
            cam,
            spr: Spr::new(),
            clip: Clip(0),
            st: Statics::default(),
            recs: vec![],
            stack: vec![],
            opacity: vec![1.0],
            atom_flags: 0,
            atom_index: 0,
            do_fog: false,
            first_vis: true,
            cull: false,
            alpha: vec![],
            grid: None,
            cur_bbox: [0.0; 6],
            selects: None,
            world_mode: false,
            all: vec![],
            trace: vec![],
            rendered: vec![],
            node_opacity: None,
            atom_opacity: 1.0,
            draw_list: vec![],
            particles: vec![],
            clutter: clutter::Manager::default(),
            porder: vec![],
            pcursor: 0,
            plast: None,
            fog_prog: None,
            set_visible: None,
            last_insert: 0,
            first_alpha_add: true,
            draw_chars: false,
            do_ui: false,
            in_view: HashMap::new(),
            palettes: HashMap::new(),
            lods: HashMap::new(),
            delayed: vec![],
            atom_child: None,
            mesh_child: None,
            alpha_extra: vec![],
            apply_shadow: false,
            shadow_list: vec![],
            maps: vec![],
            shadow_maps: 0,
        })
    }

    fn mdl(&self, id: usize) -> R<&'a Mdl> {
        self.world
            .mdls
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| "a view's archive not loaded".to_string())
    }

    // ---- the builders -------------------------------------------------------------------

    /// `VuCommand`: the tag, the count and a word; the fourth word left as it was.
    fn command(&mut self, p: u32, tag: u32, count: u32, n: u32) -> u32 {
        self.spr.set_word(p, 0, Word::V(tag));
        self.spr.set_word(p, 1, Word::V(count));
        self.spr.set_word(p, 2, Word::V(n));
        p + 1
    }

    /// `func_003B6820`: a packet begun, its cursor quadword cleared, the cursor after it.
    fn begin(&mut self) -> u32 {
        let p = self.spr.get_packet(true);
        self.spr.packet = p;
        self.st.cursor_q = p + 1;
        self.st.head = p;
        self.spr.set(p + 1, q([0; 4]));
        p + 2
    }

    /// `CTexture::CopyTextureSelect(to)`: its `m_dmaRef`'s quadwords (the selects).
    fn copy_select(&mut self, to: u32, tex: u32) -> R<u32> {
        let b = tex_block(self.assets, self.world, tex, self.selects).ok_or("a texture the hookup named is not loaded")?;
        let sel = &b[1..b.len() - 1];
        Ok(self.spr.copy(to, sel))
    }

    /// `SaveTextureSelect(select, tex, blend)`: a DMA reference to the select's fourth
    /// quadword at the saved cursor, and unless the blend is the default or already the
    /// select's, the blend register's write after it.
    fn save_select(&mut self, select: u32, tex: u32, blend: u64) -> R<()> {
        let n = select.wrapping_sub(self.spr.packet).wrapping_sub(1);
        let t = self.world.texture(self.assets, tex).ok_or("a texture not loaded")?;
        let alpha = t.select.get(16..24).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
        let need = if blend != DEFAULT_BLEND && alpha != Some(blend) { 3 } else { 1 };
        if self.st.saved_n + need > 32 {
            return Err("the saved texture selects' 32 quadwords overrun".into());
        }
        let i = self.st.saved_n;
        self.st.saved[i] = [
            Word::V(0x3000_0001),
            Word::P(Ptr::TexBlock { tex, off: 16 + 48 }),
            Word::V(STCYCL),
            Word::V(n.wrapping_add(3) | 0x6C01_8000),
        ];
        self.st.saved_n += 1;
        if need == 3 {
            self.st.saved[i + 1] = q([0x1000_0001, 0, STCYCL, n.wrapping_add(1) | 0x6C01_8000]);
            self.st.saved[i + 2] = q([blend as u32, (blend >> 32) as u32, 0x42, 0]);
            self.st.saved_n += 2;
        }
        Ok(())
    }

    /// `VuSpecularMap(&p, tag)`: a command, the band's texture select (or the default
    /// specular texture's) saved with the default blend, then `VuSpecularSetup` -- whose
    /// frame (`func_00307700`) crosses the band's direction with an `up` vector two of
    /// whose lanes are the stack's leftovers (the original's, as the decomp has it): the
    /// frame's sixteen words are [`Word::Unknown`] but for the camera's position written
    /// over their w lanes.
    fn specular_map(&mut self, cursor: &mut u32, tag: u32, band: &gamez::world::Material) -> R<bool> {
        let p = *cursor;
        if !(p + 12 < self.st.room_end) {
            return Ok(false);
        }
        let ctx = self.st.ctx;
        self.command(p, tag, ctx, 1);
        let tex = band
            .tex
            .or(self.world.spec_map_texture)
            .ok_or("a specular map with no texture (null)")?;
        let qp = p + 1;
        self.copy_select(qp, tex)?;
        self.save_select(qp, tex, DEFAULT_BLEND)?;
        // VuSpecularSetup: func_00307700(dir, unit_w) -- the up vector's unset lanes 0 (the port's
        // Z_PORT, the axis the original means) -- times the model-to-world matrix
        let look = specular_frame(&[band.f(0x20), band.f(0x24), band.f(0x28), band.f(0x2C)]);
        let m = vu0::mul(&look, &self.st.m2w);
        for i in 0..4u32 {
            let r = i as usize * 4;
            self.spr.set(qp + 6 + i, qf([m[r], m[r + 1], m[r + 2], m[r + 3]]));
        }
        self.spr.set_word(qp + 10, 0, Word::V(band.f(0x10).to_bits()));
        self.spr.set_word(qp + 10, 1, Word::V(band.f(0x30).to_bits()));
        self.spr.set_word(qp + 10, 3, Word::V(band.f(0x34).to_bits()));
        let c = &self.cam.matrix;
        let pos = vu0::apply(&self.st.w2m, &[c[12], c[13], c[14], 1.0]);
        self.spr.set_word(qp + 6, 3, Word::V(pos[0].to_bits()));
        self.spr.set_word(qp + 7, 3, Word::V(pos[1].to_bits()));
        self.spr.set_word(qp + 8, 3, Word::V(pos[2].to_bits()));
        self.spr.set(qp + 9, qf([band.f(0), band.f(4), band.f(8), band.f(0xC)]));
        *cursor = qp + 11;
        Ok(true)
    }

    /// `VuExecuteState0(p)`: a flush when no select was saved, the head tagged with the
    /// packet's length, the saved selects' references after it and a flush.
    fn execute_state0(&mut self, mut p: u32) -> u32 {
        let start = p;
        if self.st.saved_n == 0 {
            self.spr.set(p, q([FLUSHA, 0, 0, 0]));
            p += 1;
        }
        let head = start.wrapping_sub(self.spr.packet).wrapping_sub(1);
        let len = p.wrapping_sub(self.spr.packet).wrapping_sub(1);
        self.spr
            .set(self.st.head, q([len | 0x1000_0000, 0, STCYCL, (head << 16) | 0x6C00_8000]));
        if self.st.saved_n > 0 {
            let s = self.st.saved[..self.st.saved_n].to_vec();
            p = self.spr.copy(p, &s);
            self.st.saved_n = 0;
            self.spr.set(p, q([0x1000_0000, 0, FLUSHA, 0]));
            p += 1;
        }
        p
    }

    /// `func_003B6870(q, node)`: the camera's seven clip points into model space, the
    /// model-to-world matrix, the tint channel, the added colour and the light scale.
    fn lights_header(&mut self, qp: u32, node: &Node) -> u32 {
        for i in 0..7 {
            let v = vu0::transform4(&self.st.w2m, &self.cam.clipset[i]);
            self.spr.set(qp + 4 + i as u32, qf(v));
        }
        for i in 0..4 {
            let r: [f32; 4] = self.st.m2w[4 * i..4 * i + 4].try_into().unwrap();
            self.spr.set(qp + i as u32, qf(r));
        }
        if self.st.tint {
            let ch = (u32::from_le_bytes(node.params[0x58..0x5C].try_into().unwrap()) >> 16 & 3) as usize;
            let t = if ch < 2 || !self.st.tint_fade {
                self.st.light_tint[ch]
            } else {
                let z = self.cam.get_z(&[self.st.m2w[12], self.st.m2w[13], self.st.m2w[14]]);
                let f = if !(z < 800.0) {
                    0.0
                } else if z <= 500.0 {
                    1.0
                } else {
                    (1.0 / 300.0) * (800.0 - z)
                };
                let (a, b) = (self.st.light_tint[0], self.st.light_tint[ch]);
                let d: [f32; 4] = std::array::from_fn(|i| b[i] - a[i]);
                let s: [f32; 4] = std::array::from_fn(|i| d[i] * f);
                std::array::from_fn(|i| a[i] + s[i])
            };
            self.spr.set(qp + 12, qf(t));
        }
        let c = self.st.add_color;
        self.spr.set(qp + 11, qf([c[0], c[1], c[2], self.st.light_scale_hdr]));
        self.spr.set_word(self.st.cursor_q, 3, Word::V(1));
        qp + 13
    }

    /// `func_003B6B20(node, n, scale)`: the lights' packet, kicked.
    fn lights_packet(&mut self, node: &Node, n: u32, scale: f32) -> R<()> {
        self.st.flavour = n;
        self.st.light_scale_hdr = scale;
        let p = self.spr.get_packet(true);
        self.spr.packet = p;
        self.st.head = p;
        self.st.cursor_q = p + 1;
        self.spr.set(p + 1, q([0; 4]));
        let mut p = self.lights_header(p + 2, node);
        let lit = self.st.lighting;
        if lit && self.st.custom_light != -1 {
            self.st.global_light_scale = (1.0 / 127.0) * self.st.custom_light as f32;
        } else {
            self.spr.set_word(self.st.cursor_q, 0, Word::V(0));
        }
        if lit && self.st.apply_local_lights && self.st.local_light_cnt != 0 {
            for l in self.st.local_buf.clone() {
                self.spr.set(p, qf(l));
                p += 1;
            }
            let n = (self.st.local_light_cnt * 2) as u32;
            self.spr.set_word(self.st.cursor_q, 1, Word::V(n));
        }
        p = self.execute_state0(p);
        self.spr.kick(p, true);
        Ok(())
    }

    /// `CVisual::NodeSetup(atom, node, m)`.
    fn node_setup(&mut self, atom_flags: u32, atom_a0: i8, node: &Node, m: &M44) {
        self.st.m2w = *m;
        self.st.w2m = vu0::inverse_uniform_scale(m);
        let nf = node.flags();
        if !self.st.shadow_pass && (atom_flags & F_DYN_MOTION != 0 || nf & F_DYN_LIGHT != 0) {
            self.st.lighting = true;
            self.st.global_light_scale = if atom_a0 < 0 { 1.0 } else { (1.0 / 127.0) * atom_a0 as f32 };
            self.st.apply_local_lights = nf & F_CLUTTER == 0;
        } else {
            self.st.lighting = false;
            self.st.apply_local_lights = false;
        }
    }

    /// `VuObjectSetup(p)`.
    fn object_setup(&mut self, p: u32, h: &Head) -> u32 {
        self.spr.set(p + 1, qf(self.st.lens));
        let w0 = if h.w1c == -2 { 63 } else { self.st.clip_word >> 8 };
        self.spr.set_word(p, 0, Word::V(w0));
        let ls = if h.flags & 0x40 != 0 { self.st.global_light_scale } else { 0.0 };
        self.spr.set_word(p, 1, Word::V(ls.to_bits()));
        let amb = if h.flags & 0x20 != 0 { self.st.ambient } else { 0.0 };
        self.spr.set_word(p, 2, Word::V(amb.to_bits()));
        if self.st.fog_enable {
            let fog = if self.st.landmark {
                self.cam.lm_fog_alt
            } else if self.cam.alt_fog() && h.flags & (1 << 19) != 0 {
                self.cam.fog_alt
            } else {
                NO_ALT_FOG
            };
            let mut a = vu0::transform4(&self.st.w2m, &fog[0]);
            let mut b = vu0::transform4(&self.st.w2m, &fog[1]);
            if self.st.landmark {
                a[3] = 255.0;
                b[3] = 0.0;
            } else {
                a[3] = self.cam.p[crate::camera::p::FOG_A];
                b[3] = self.cam.p[crate::camera::p::FOG_B];
            }
            self.spr.set(p + 2, qf(a));
            self.spr.set(p + 3, qf(b));
        }
        self.spr.set_word(self.st.cursor_q, 3, Word::V(8));
        p + 4
    }

    /// `VuDetailMap(&p, tag, detail)`.
    fn detail_map(&mut self, cursor: &mut u32, tag: u32, l: &Layer) -> R<bool> {
        let mut qp = *cursor;
        for e in &l.entries {
            if self.st.range_sq <= l.range_sq {
                if !(qp + 9 < self.st.room_end) {
                    return Ok(false);
                }
                let p = *cursor;
                qp = p + 1;
                let ctx = self.st.ctx;
                self.command(p, tag, ctx, 1);
                let tex = e.0.ok_or("a detail entry with no texture (null)")?;
                self.copy_select(qp, tex)?;
                if e.1 != 0 {
                    let w = self.spr.word(qp + 1, 0);
                    let v = match w {
                        Word::V(v) => Word::V((v & 0xFFFF_0000) | e.1 as u32),
                        _ => Word::Unknown,
                    };
                    self.spr.set_word(qp + 1, 0, v);
                }
                if self.cam.detail_ofs != 0 {
                    let w = self.spr.word(qp + 2, 1);
                    let v = match w {
                        Word::V(v) => {
                            let tbp = (v & 0xFFF).wrapping_add(self.cam.detail_ofs & 0xFFFF) & 0xFFF;
                            Word::V((v & !0xFFF) | tbp)
                        }
                        _ => Word::Unknown,
                    };
                    self.spr.set_word(qp + 2, 1, v);
                }
                self.spr.set_word(qp + 7, 0, Word::V(e.2.to_bits()));
                qp += 8;
                *cursor = qp;
            }
        }
        Ok(true)
    }

    /// `VuMapPasses(p, detail)`: the detail layer's pass, then the specular map's (op 15's
    /// light, shadow and projected lists are empty) -- the first out of room ends them.
    fn map_passes(&mut self, mut p: u32, detail: Option<&Layer>, band: Option<&gamez::world::Material>) -> R<u32> {
        let (dt, st) = if self.st.flavour != 0 { (48, 52) } else { (50, 54) };
        let ok = match detail {
            Some(l) => self.detail_map(&mut p, dt, l)?,
            None => true,
        };
        if ok {
            let ctx = self.st.ctx;
            p = self.command(p, 114, ctx, 1);
            let mut ok = true;
            if let Some(b) = band {
                ok = self.specular_map(&mut p, st, b)?;
            }
            // (no projected maps)
            if ok && self.st.shadows != 0 {
                let sh = if self.st.flavour != 0 { 60 } else { 62 };
                self.shadow_map(&mut p, sh)?;
            }
        }
        let ctx = self.st.ctx;
        Ok(self.command(p, 116, ctx, 1))
    }

    /// `VuBatchProgram(p, multipass, detail)`.
    fn batch_program(&mut self, mut p: u32, h: &Head, band: Option<&gamez::world::Material>, detail: Option<&Layer>) -> R<u32> {
        let multipass = band.is_some() || self.st.shadows != 0;
        let start = p;
        let extra = detail.is_some() && self.st.details_draw || multipass;
        let lit = self.st.lighting && h.flags & (1 << 4) != 0;
        let (fog, local) = (self.st.fog_enable, self.st.apply_local_lights && self.st.local_light_cnt != 0);
        let nl = self.st.local_light_cnt as u32;
        if h.w1c == 3 {
            self.st.ctx = 0;
            self.st.room_end = p + 57;
            if h.utype == 1 {
                p = self.command(p, 82, 0, 1);
                p = self.command(p, 102, 0, 1);
                self.st.ctx += 2;
            } else {
                p = self.command(p, if h.flags & (1 << 17) != 0 { 112 } else { 104 }, 0, 1);
                self.st.ctx += 1;
            }
            if h.flags & 8 != 0 {
                p = self.command(p, 6, 0, 1);
                self.st.ctx += 1;
            }
            if self.st.flavour != 0 {
                if extra {
                    p = self.command(p, 100, 0, 1);
                    self.st.ctx += 1;
                }
                p = self.command(p, 8, 0, 1);
                let c = self.st.ctx;
                if fog {
                    p = self.command(p, 16, c, 1);
                }
                if lit {
                    p = self.command(p, 84, c, 1);
                    if local {
                        p = self.command(p, 32, c, nl);
                    }
                    p = self.command(p, 24, c, 1);
                }
                if self.st.tint {
                    p = self.command(p, 92, c, 1);
                }
                p = self.command(p, 40, c, 1);
                if multipass || detail.is_some() {
                    p = self.map_passes(p, detail, band)?;
                }
            } else {
                p = self.command(p, 2, 0, 1);
                self.st.ctx += 1;
                let c = self.st.ctx;
                p = self.command(p, 10, c, 1);
                if extra {
                    p = self.command(p, 100, 0, 1);
                }
                if fog {
                    p = self.command(p, 18, c, 1);
                }
                if lit {
                    p = self.command(p, 86, c, 1);
                    if local {
                        p = self.command(p, 34, c, nl);
                    }
                    p = self.command(p, 26, c, 1);
                }
                if self.st.tint {
                    p = self.command(p, 94, c, 1);
                }
                p = self.command(p, 42, c, 1);
                if multipass || detail.is_some() {
                    p = self.map_passes(p, detail, band)?;
                }
                let c = self.st.ctx;
                p = self.command(p, 76, c, 1);
            }
        } else {
            self.st.ctx = 0;
            p = self.command(p, 72, 0, 1);
            self.st.ctx += 1;
            p = self.command(p, 4, 0, 1);
            self.st.ctx += 1;
            let c = self.st.ctx;
            p = self.command(p, 12, c, 1);
            if fog {
                p = self.command(p, 20, c, 1);
            }
            if lit {
                p = self.command(p, 88, c, 1);
                p = self.command(p, 28, c, 1);
            }
            if self.st.tint {
                p = self.command(p, 96, c, 1);
            }
            p = self.command(p, 44, c, 1);
            p = self.command(p, 78, c, 1);
        }
        let c = self.st.ctx;
        p = self.command(p, 66, c, 1);
        self.spr.set_word(self.st.cursor_q, 2, Word::V(p.wrapping_sub(start)));
        Ok(self.execute_state0(p))
    }

    /// `SprSend(p, src, qwc)`: the chain's quadwords through the packets, kicked.
    fn spr_send(&mut self, mut p: u32, src: &[Q]) -> u32 {
        let qwc = src.len() as u32;
        let mut left = qwc;
        let mut at = 0usize;
        while left != 0 {
            let n = self.spr.room(p).min(left);
            left -= n;
            p = self.spr.copy(p, &src[at..at + n as usize]);
            at += n as usize;
            if left != 0 {
                p = self.spr.kick(p, true);
            }
        }
        if qwc * 3 / 2 > self.spr.room(p) {
            p = self.spr.kick(p, true);
        }
        self.spr.kick(p, true)
    }

    /// The chain's quadwords from a position: a cloned mesh's copy (`pre`: its first select's
    /// position and its quadwords) or the archive's.
    fn chain_pre(&self, pre: &Option<(usize, Vec<Q>)>, mdl: &Mdl, pos: usize, n: u32) -> R<Vec<Q>> {
        match pre {
            Some((at, c)) => {
                let i = pos.checked_sub(*at).ok_or("a chain before its copy")? / 16;
                c.get(i..i + n as usize).map(|s| s.to_vec()).ok_or_else(|| "a chain past its copy".to_string())
            }
            None => self.chain_q(mdl, pos, n),
        }
    }

    /// The chain's quadwords from a position.
    fn chain_q(&self, mdl: &Mdl, pos: usize, n: u32) -> R<Vec<Q>> {
        (0..n as usize)
            .map(|i| mdl_q(self.world, self.assets, mdl, pos + 16 * i).ok_or_else(|| "a chain past its archive".to_string()))
            .collect()
    }

    /// `CVisual::Render` / `VuUpdate`.
    fn vu_update(&mut self, v: &Visual) -> R<()> {
        if v.views.is_empty() {
            return Ok(());
        }
        let h = head_of(v);
        let mut pre: Option<(usize, Vec<Q>)> = None;
        let (at, mdl) = if h.utype == 1 {
            // a cloned mesh: m_lodMesh[vid] is the level SetLOD chose, its selects pointed at the
            // clone's palette and the archive's block (SetMeshBuffer)
            let child = self.mesh_child.ok_or("a mesh visual on a plain node (no clone)")?;
            let vid = *self.st.vids.last().ok_or("the view stack empty (a break)")?;
            if vid != 0 {
                return Err("a mesh's m_lodMesh[vid] past its one view".into());
            }
            let lod = self.lods.get(&child).copied().unwrap_or(0);
            let (mdl, at, chain) = self.clone_chain(child, lod)?;
            pre = Some((at + 16, chain));
            (at, mdl)
        } else {
            let vid = *self.st.vids.last().ok_or("the view stack empty (a break)")?;
            let at = usize::try_from(vid)
                .ok()
                .and_then(|i| v.views.get(i))
                .ok_or("m_lodMesh[vid] past its views")?
                .ok_or("a view with no buffer (null)")?;
            (at, self.mdl(v.mdl.ok_or("a view with no archive")?)?)
        };
        let ls = layers(v)?;
        self.st.saved_n = 0;
        // GetChainData
        let hb = mdl.data.get(at..at + 16).ok_or("a head past its archive")?;
        self.st.chain = at + 16;
        self.st.chain_qwc = u16::from_le_bytes([hb[0], hb[1]]) as u32;
        self.st.sub_qwc = u16::from_le_bytes([hb[14], hb[15]]) as u32;
        if self.st.sub_qwc != 0 {
            self.st.sub_ofs = u16::from_le_bytes([hb[12], hb[13]]) as u32;
            self.st.sub = Some(self.st.chain + 16 * self.st.sub_ofs as usize);
            self.st.chain_qwc = self.st.chain_qwc.wrapping_sub(self.st.sub_qwc);
        } else {
            self.st.sub = None;
        }
        // DetailChain
        self.st.details_draw = if !ls.is_empty() && self.st.apply_detail && h.flags & 0x4000 != 0 {
            let mut d = 0;
            if ls[0].count8 < self.st.chain_qwc {
                self.st.chain_qwc = ls[0].count8;
                d = 1;
            }
            if self.st.sub_qwc != 0 {
                while d < ls.len() {
                    if ls[d].count8 >= self.st.sub_ofs {
                        self.st.sub_qwc = ls[d].count8 - self.st.sub_ofs;
                        break;
                    }
                    d += 1;
                }
            }
            true
        } else {
            false
        };
        if self.st.shadow_pass {
            // the shadow pass (0x4B4A60): one packet -- the object header, the opening commands by
            // type and flag bits 17 and 3, then 8, 64 and 66; the chain sent after it
            let p = self.begin();
            let mut p = self.object_setup(p, &h);
            let start = p;
            self.st.ctx = 0;
            if h.utype == 1 {
                p = self.command(p, 82, 0, 1);
                p = self.command(p, 102, 0, 1);
                self.st.ctx += 2;
            } else {
                p = self.command(p, if h.flags & (1 << 17) != 0 { 112 } else { 104 }, 0, 1);
                self.st.ctx += 1;
            }
            if h.flags & 8 != 0 && h.utype != 1 {
                p = self.command(p, 6, 0, 1);
                self.st.ctx += 1;
            }
            p = self.command(p, 8, 0, 1);
            let c = self.st.ctx;
            p = self.command(p, 64, c, 1);
            p = self.command(p, 66, c, 1);
            self.spr.set_word(self.st.cursor_q, 2, Word::V(p.wrapping_sub(start)));
            let p = self.execute_state0(p);
            let src = self.chain_pre(&pre, mdl, self.st.chain, self.st.chain_qwc)?;
            self.spr_send(p, &src);
            return Ok(());
        }
        // the multipass maps: the light and projected lists are empty (the world's only light maps
        // are its shadows); the shadow maps' count by flag bit 15, the specular map's switch -- a
        // resolved material band (type 2)
        let mut shadows = 0;
        if self.st.apply_multipass && h.flags & 0x4000 != 0 && h.flags & 0x8000 != 0 {
            shadows = self.shadow_list.len();
        }
        let mut band = None;
        if self.st.apply_multipass && h.flags & 0x4000 != 0 && h.material != 0 {
            let b = self
                .world
                .materials
                .get(h.material as usize - 1)
                .ok_or("a material index past the table (null)")?;
            if b.ty() == 2 {
                if b.unresolved {
                    return Err("a specular band whose texture word the data never resolved".into());
                }
                band = Some(b);
            }
        }
        let multipass = band;
        self.st.shadows = shadows;
        let p = self.begin();
        let p = self.object_setup(p, &h);
        let p = self.execute_state0(p);
        let mut p = self.spr.kick(p, true);
        let draw: &[Layer] = if self.st.details_draw { &ls } else { &[] };
        let n = self.st.chain_qwc;
        if n != 0 {
            let src = self.chain_pre(&pre, mdl, self.st.chain, n)?;
            let b = self.begin();
            let b = self.batch_program(b, &h, multipass, None)?;
            p = self.spr_send(b, &src);
        }
        let mut i = 0;
        let mut split = false;
        while i < draw.len() {
            let d = &draw[i];
            if self.st.sub.is_some() && d.count8 >= self.st.sub_ofs {
                split = true;
                break;
            }
            let src = self.chain_pre(&pre, mdl, self.st.chain + 16 * d.count8 as usize, d.a)?;
            let b = self.begin();
            let b = self.batch_program(b, &h, multipass, Some(d))?;
            p = self.spr_send(b, &src);
            i += 1;
        }
        let n = self.st.sub_qwc;
        if n != 0 {
            let src = self.chain_pre(&pre, mdl, self.st.sub.unwrap_or(0), n)?;
            let b = self.begin();
            let b = self.batch_program(b, &h, multipass, None)?;
            p = self.spr_send(b, &src);
        }
        if split {
            while i < draw.len() {
                let d = &draw[i];
                let src = self.chain_pre(&pre, mdl, self.st.chain + 16 * d.count8 as usize, d.a)?;
                let b = self.begin();
                let b = self.batch_program(b, &h, multipass, Some(d))?;
                p = self.spr_send(b, &src);
                i += 1;
            }
        }
        // VuDecals: the view's decal list is empty after a load (AddView pushes 0)
        self.spr.kick(p, false);
        Ok(())
    }
}

/// `CPnt3D::Normalize`.
fn normalize3(v: &mut [f32; 3]) {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        v[0] *= inv;
        v[1] *= inv;
        v[2] *= inv;
    }
}

/// `CNode::ComputeFacadeMatrix(view, out)`: the node turned to face the camera about y
/// (1), or about y and then x (2); the top three rows replaced.
fn facade(kind: u32, view: &M44, out: &mut M44) {
    let mut dir = [out[12] - view[12], out[13] - view[13], out[14] - view[14]];
    let mut m = vu0::IDENTITY;
    match kind {
        1 => {
            dir[1] = 0.0;
            normalize3(&mut dir);
            m[0] = dir[2];
            m[2] = -dir[0];
            m[8] = dir[0];
            m[10] = dir[2];
        }
        2 => {
            normalize3(&mut dir);
            let mut flat = dir;
            flat[1] = 0.0;
            normalize3(&mut flat);
            m[0] = flat[0];
            m[2] = -flat[2];
            m[8] = flat[2];
            m[10] = flat[0];
            let r = vu0::transform4(&m, &[dir[0], dir[1], dir[2], 0.0]);
            m[0] = flat[2];
            m[2] = -flat[0];
            m[8] = flat[0];
            m[10] = flat[2];
            let mut rx = vu0::IDENTITY;
            rx[5] = r[0];
            rx[6] = -r[1];
            rx[9] = r[1];
            rx[10] = r[0];
            m = vu0::mul(&m, &rx);
        }
        _ => return,
    }
    out[..12].copy_from_slice(&m[..12]);
}

/// `func_00307700(zd, (0, 0, 0, 1), out)` (zmath_main.cpp) on the port's libvu0: an up axis
/// across the direction (x unless the direction leans more along z than x, then z; its other lanes
/// 0 under the port's Z_PORT), `yd` their cross product normalised and turned up, then
/// `sceVu0CameraMatrix(out, p, zd, yd)`: x = yd x zd and zd normalised, y = z x x, the rigid inverse.
fn specular_frame(zd: &[f32; 4]) -> M44 {
    let outer = |a: &[f32; 4], b: &[f32; 4]| {
        [
            a[1] * b[2] - b[1] * a[2],
            a[2] * b[0] - b[2] * a[0],
            a[0] * b[1] - b[0] * a[1],
            0.0f32,
        ]
    };
    let mut up = [0f32; 4];
    if zd[0].abs() < zd[2].abs() {
        up[0] = 1.0;
    } else {
        up[2] = 1.0;
    }
    up[3] = 1.0;
    let mut yd = vu0::normalize(&outer(zd, &up));
    if yd[1] < 0.0 {
        yd[0] = -yd[0];
        yd[1] = -yd[1];
        yd[2] = -yd[2];
    }
    let mut m0 = vu0::IDENTITY;
    let x = vu0::normalize(&outer(&yd, zd));
    let z = vu0::normalize(zd);
    let y = outer(&z, &x);
    m0[0..4].copy_from_slice(&x);
    m0[4..8].copy_from_slice(&y);
    m0[8..12].copy_from_slice(&z);
    // sceVu0TransMatrix by p = (0, 0, 0, 1): each lane plus 0
    m0[12] += 0.0;
    m0[13] += 0.0;
    m0[14] += 0.0;
    vu0::invers(&m0)
}

/// `CNode::GetRadius`: the root of the larger corner's squared length (its own box).
fn radius(n: &Node) -> f32 {
    let b = n.bbox();
    let a = b[0] * b[0] + b[1] * b[1] + b[2] * b[2];
    let c = b[3] * b[3] + b[4] * b[4] + b[5] * b[5];
    (if a > c { a } else { c }).sqrt()
}

/// The eight corners `BoxCorners4` lists, w 1.
fn corners(b: &[f32; 6]) -> [[f32; 4]; 8] {
    let (n, x) = ([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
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

/// `func_003084F0`: no translation, a unit diagonal, as bits.
fn is_identity(m: &M44) -> bool {
    let w = |i: usize| m[i].to_bits();
    w(12) == 0 && w(13) == 0 && w(14) == 0 && w(0) == 0x3F80_0000 && w(5) == 0x3F80_0000 && w(10) == 0x3F80_0000
}

/// `DrawLOD(band, d, &opacity)` over a `CLOD_band`'s 0x20 bytes.
fn draw_lod(band: &[u8; 0x20], d: f32, opacity: &mut f32) -> bool {
    let f = |i: usize| f32::from_le_bytes(band[4 * i..4 * i + 4].try_into().unwrap());
    let (min_near, min_far, min_inv, max_near, max_far, max_inv) = (f(0), f(1), f(2), f(3), f(4), f(5));
    let fades = u32::from_le_bytes(band[0x18..0x1C].try_into().unwrap());
    let (min_fade, max_fade) = (fades & 1 != 0, fades & 2 != 0);
    if d <= min_near || !(d < max_far) {
        return false;
    }
    if !min_fade && !max_fade {
        return true;
    }
    if !(d < min_far) && d <= max_near {
        return true;
    }
    if min_fade && d <= min_far {
        *opacity *= min_inv * (d - min_near);
        return true;
    }
    if max_fade && !(d < max_near) {
        *opacity *= max_inv * (max_far - d);
        return true;
    }
    true
}

impl<'a> Frame<'a> {
    fn take(&mut self) -> Vec<Vec<Q>> {
        let k = self.spr.take();
        if self.world_mode {
            self.all.extend(k.iter().cloned());
        }
        k
    }

    /// The kicks so far (op 17's trace positions).
    fn kick_at(&self) -> usize {
        self.all.len() + self.spr.kicks.len()
    }

    /// A trace entry (op 17's hooks), in world mode.
    fn tr(&mut self, kind: u8, name: Option<&[u8]>) {
        if self.world_mode {
            let at = self.kick_at();
            self.trace.push((kind, at, name.map(|n| n.to_vec())));
        }
    }

    fn top(&self) -> M44 {
        *self.stack.last().unwrap()
    }

    /// `zVid_ZTestOnWriteSet(on)` (`AlphaEnable`'s): one DMA reference in a packet of its
    /// own, kicked (not captured by op 15; its packet moves the ring on).
    fn ztest(&mut self) {
        self.ztest_set(true);
    }

    /// `zVid_ZTestOnWriteSet(on)`: `zon_writeon_dmaref` or `zon_writeoff_dmaref` (OVL1's, a `ref`
    /// to two quadwords of the image with FLUSH, DIRECT 2) copied into a packet and kicked. Op 15
    /// captures none of them (the op-15 walk drops the kick); op 17 does.
    fn ztest_set(&mut self, on: bool) {
        let p = self.spr.get_packet(false);
        let at = if on { ZON_WRITEON } else { ZON_WRITEOFF };
        self.spr.set(
            p,
            [
                Word::V(0x3000_0002),
                Word::P(Ptr::Image(at)),
                Word::V(0x1100_0000),
                Word::V(0x5000_0002),
            ],
        );
        self.spr.fifo_kick(p, 1);
        if !self.world_mode {
            self.spr.kicks.pop();
        }
    }

    /// `CVisual::LandmarkEnable(on)`.
    fn landmark_enable(&mut self, on: bool) {
        self.st.landmark = on;
        self.st.lighting = !on;
    }

    /// RenderWorld's prelude, then the atoms `first..last` (op 15's), then the alpha pass.
    /// The camera block's kick first; every record as op 15 sends it.
    pub fn render(&mut self, flags: u32, first: i32, count: i32) -> (Vec<Vec<Q>>, u32, u32) {
        // the frame's prelude: the unit matrix and view 0, CWorld::Update's lights, the block
        self.stack.push(vu0::IDENTITY);
        self.st.vids.push(0);
        let g = self.world.global_light;
        self.cam.global_lights(&g);
        let block: Vec<Q> = self.cam.frame.as_chunks::<4>().0.iter().map(|c| q(*c)).collect();
        for (i, b) in block.iter().enumerate() {
            self.spr.set(crate::spr::FRAME_AT + i as u32, *b);
        }
        self.spr.fifo_kick(crate::spr::FRAME_AT, crate::camera::FRAME_QWC as u32);
        let frame = self.take();
        self.ztest(); // AlphaEnable(false)
        let world: Vec<&Node> = self.world.tree.children.iter().filter(|n| n.ty() != 10).collect();
        let nworld = world.len();
        let mut atoms = world;
        if flags & 2 != 0 {
            atoms.extend(self.world.landmarks.iter());
        }
        let total = atoms.len() as u32;
        let last = if count < 0 {
            atoms.len()
        } else {
            (first as usize + count as usize).min(atoms.len())
        };
        self.cull = flags & 1 != 0;
        for (a, node) in atoms.iter().enumerate().take(last).skip(first.max(0) as usize) {
            if let Err(why) = self.atom(node, a, a >= nworld) {
                self.recs.push(Rec::Refused(why));
                return (frame, total, nworld as u32);
            }
        }
        self.landmark_enable(false);
        if let Err(why) = self.alpha_pass() {
            self.recs.push(Rec::Refused(why));
        }
        (frame, total, nworld as u32)
    }

    fn atom(&mut self, node: &Node, a: usize, lm: bool) -> R<()> {
        let f = node.flags();
        self.atom_flags = f;
        self.atom_index = a as i32;
        // (m_Opacity is the constructor's 1.0 on every loaded node: never faint)
        if f & F_HAS_VISUALS != 0 && !(f & F_APPLY_CLIP != 0 && !self.cam.can_see_region(1 << (f >> 13 & 0x1F))) {
            self.do_fog = false;
            let pos = [node.matrix()[12], node.matrix()[13], node.matrix()[14]];
            if lm {
                self.cam.fov_mask = 16175;
                self.do_fog = f & F_FOG != 0 && self.cam.test_landmark_fog(&pos, radius(node));
                self.landmark_enable(node.params[0x5A] & 4 == 0);
            } else {
                self.cam.fov_mask = if f & F_APPLY_CLIP != 0 { 16191 } else { 16175 };
                if f & F_BUMPMAP == 0 {
                    self.landmark_enable(false);
                    self.do_fog = f & F_FOG != 0 && self.cam.test_fog(&pos, radius(node));
                }
            }
            let status = if f & F_HAS_MESH != 0 { 5 } else { 0 };
            self.recs.push(Rec::Atom {
                atom: a as i32,
                fog: self.do_fog as i32,
                fov_mask: self.cam.fov_mask,
                status,
            });
            if status == 5 {
                return Ok(());
            }
            self.node(node, node, None, 0, 0)?;
            if lm {
                self.cam.fov_mask = 16191;
            }
        } else {
            self.recs.push(Rec::Atom {
                atom: a as i32,
                fog: -1,
                fov_mask: 0,
                status: -1,
            });
        }
        Ok(())
    }

    /// `RenderNode(node, fov)` as op 15 walks it.
    fn node(&mut self, atom: &Node, node: &Node, parent_box: Option<[f32; 6]>, mut fov: u32, depth: i32) -> R<()> {
        self.tr(2, Some(&node.name));
        let own_opacity = self.node_opacity.take().unwrap_or(node.opacity);
        let f = node.flags();
        let rec = |status: i32, fov: i32, clip: u32, matrix: M44, opacity: f32| Rec::Node {
            atom: 0,
            depth,
            name: node.name.clone(),
            status,
            fov,
            clip,
            matrix,
            opacity,
        };
        let ai = self.atom_index;
        let push = |s: &mut Self, mut r: Rec| {
            if let Rec::Node { atom, .. } = &mut r {
                *atom = ai;
            }
            s.recs.push(r);
        };
        if f & F_ACTIVE == 0
            || f & F_HAS_VISUALS == 0
            || (f & F_APPLY_CLIP != 0 && !self.cam.can_see_region(1 << (f >> 13 & 0x1F)))
            || own_opacity < 1.0 / 128.0
        {
            push(self, rec(1, -1, 0, [0.0; 16], 0.0));
            return Ok(());
        }
        let own_box = node.bbox();
        let bbox = if f & F_PARENT_BBOX != 0 {
            parent_box.ok_or("a node using its parent's box at the top")?
        } else {
            own_box
        };
        let nm = node.matrix();
        let identity = is_identity(&nm);
        let m = if identity { self.top() } else { vu0::mul(&self.top(), &nm) };
        if !identity {
            self.stack.push(m);
        }
        let mut m = m;
        if f & F_FACADE != 0 {
            // ComputeFacadeMatrix(camera, m): the stack's top turned in place (the parent's
            // own when this node's matrix is the unit one)
            facade(f >> 8 & 3, &self.cam.matrix, &mut m);
            *self.stack.last_mut().unwrap() = m;
        }
        if fov != 1 {
            let w = |i: usize| m[i].to_bits();
            let scales = w(0) != 0x3F80_0000 || w(5) != 0x3F80_0000 || w(10) != 0x3F80_0000;
            let c = if !scales {
                let a = vu0::transform3(&m, &[bbox[0], bbox[1], bbox[2]]);
                let b = vu0::transform3(&m, &[bbox[3], bbox[4], bbox[5]]);
                // func_002A94E0: the box put in order axis by axis
                let mut bx = [a[0], a[1], a[2], b[0], b[1], b[2]];
                for k in 0..3 {
                    if bx[k] > bx[k + 3] {
                        bx.swap(k, k + 3);
                    }
                }
                corners(&bx)
            } else {
                corners(&bbox).map(|p| vu0::transform4(&m, &p))
            };
            let (v, cw) = self.cam.test_fov(&mut self.clip, &c);
            fov = v as u32;
            self.st.clip_word = cw;
            if fov == 2 && self.cull {
                push(self, rec(3, fov as i32, cw, [0.0; 16], 0.0));
                if !identity {
                    self.stack.pop();
                }
                return Ok(());
            }
        }
        if f & F_BUMPMAP != 0 && !self.draw_chars {
            if self.world_mode
                && std::ptr::eq(node, atom)
                && let Some(c) = self.atom_child
            {
                self.in_view.insert(c, true);
            }
            push(self, rec(4, -1, 0, [0.0; 16], 0.0));
            if !identity {
                self.stack.pop();
            }
            return Ok(());
        }
        self.st.vids.push(node.vid as i32);
        // PushNodeOpacity
        let pushed = own_opacity < 0.992_187_5;
        if pushed {
            let top = *self.opacity.last().unwrap();
            self.opacity.push(own_opacity * top);
        }
        let op = *self.opacity.last().unwrap();
        push(self, rec(0, fov as i32, self.st.clip_word, m, op));
        if !node.visuals.is_empty() {
            self.cur_bbox = bbox;
            self.visuals(atom, node, fov)?;
        }
        for c in &node.children {
            if c.flags() & F_HAS_MESH != 0 && self.world_mode {
                self.tr(4, Some(&c.name));
                return Err("RenderMesh (a mesh child): not written".into());
            } else if c.flags() & F_HAS_MESH != 0 {
                self.recs.push(Rec::Node {
                    atom: ai,
                    depth: depth + 1,
                    name: c.name.clone(),
                    status: 5,
                    fov: -1,
                    clip: 0,
                    matrix: [0.0; 16],
                    opacity: 0.0,
                });
            } else if depth < 60 {
                self.node(atom, c, Some(bbox), fov, depth + 1)?;
            }
        }
        if !identity {
            self.stack.pop();
        }
        if pushed {
            self.opacity.pop();
        }
        self.st.vids.pop();
        Ok(())
    }

    /// `RenderVisual(node, fov)`.
    fn visuals(&mut self, atom: &Node, node: &Node, fov: u32) -> R<()> {
        let n0 = self.recs.len();
        let r = self.visuals_counted(atom, node, fov);
        // RenderVisual's count: a visual past its LOD band (drawn, kept or too faint)
        if self.recs[n0..].iter().any(|r| matches!(r, Rec::Visual { state, .. } if *state != 0)) {
            self.rendered.push(node.name.clone());
        }
        r
    }

    fn visuals_counted(&mut self, atom: &Node, node: &Node, fov: u32) -> R<()> {
        let m = self.top();
        let mut opacity = *self.opacity.last().unwrap();
        for (vi, vr) in node.visuals.iter().enumerate() {
            let v = vr.borrow();
            let h = head_of(&v);
            // RenderVisual's one `opacity` for all the node's visuals: DrawLOD fades it for the
            // visuals after (op 15's walk takes a copy per visual; op 17 runs the decomp's)
            let mut op = opacity;
            if h.lod != 0 {
                let d = self.cam.scaled_range_sq(&[m[12], m[13], m[14]]);
                let lod = self.world.lod.as_ref().ok_or("an LOD table the read overran")?;
                if let Some(band) = lod.get(h.lod as usize - 1)
                    && !draw_lod(band, d, &mut op)
                {
                    if self.world_mode {
                        opacity = op;
                    }
                    self.recs.push(Rec::Visual {
                        index: vi as i32,
                        state: 0,
                        fog: false,
                        range: 0.0,
                        detail: false,
                        setup: None,
                        kicks: vec![],
                    });
                    continue;
                }
            }
            if self.world_mode {
                opacity = op;
            }
            self.st.fog_enable = self.do_fog && h.flags & 2 != 0;
            let mut range = 0.0;
            let ls = layers(&v)?;
            if !ls.is_empty() {
                let c = vu0::transform3(&m, &h.centroid);
                let d = self.cam.scaled_range_sq(&c);
                self.st.range_sq = d;
                range = d;
                self.st.apply_detail = ls.iter().any(|l| d <= l.range_sq);
            }
            let alpha = self.atom_flags & F_HAS_MESH == 0
                && !self.do_ui
                && ((h.flags & 1 != 0 && h.flags & 0x100 == 0) || op < 1.0);
            if alpha {
                let faint = op <= 1.0 / 128.0;
                self.recs.push(Rec::Visual {
                    index: vi as i32,
                    state: if faint { 3 } else { 2 },
                    fog: false,
                    range: 0.0,
                    detail: false,
                    setup: None,
                    kicks: vec![],
                });
                if faint {
                    continue;
                }
                if std::env::var_os("MSTART_ALPHA_TRACE").is_some() {
                    eprintln!("[alpha] atom {} node {} vis {} flags {:x} op {} atomflags {:x} tex {:?}", String::from_utf8_lossy(&atom.name), String::from_utf8_lossy(&node.name), vi, h.flags, op, self.atom_flags, v.textures);
                }
                self.alpha.push(Kept {
                    m,
                    atom: atom.clone(),
                    node: node.clone(),
                    vis: vr.clone(),
                    vis_index: vi as i32,
                    atom_index: self.atom_index,
                    fov,
                    add_color: self.st.add_color,
                    light_scale: self.st.global_light_scale,
                    opacity: op,
                    lighting: self.st.lighting,
                    fog: self.st.fog_enable,
                    vid: *self.st.vids.last().unwrap(),
                    bbox: self.cur_bbox,
                    range: if h.flags & 0x40000 != 0 {
                        100_000_000.0
                    } else {
                        self.cam.scaled_range_sq(&vu0::transform3(&m, &h.centroid))
                    },
                });
                if self.world_mode {
                    self.alpha_insert(self.alpha.len() - 1);
                }
                continue;
            }
            let mut setup = None;
            if self.first_vis {
                self.first_vis = false;
                self.node_setup(atom.flags(), atom.shade, node, &m);
                if self.st.apply_local_lights {
                    let b = self.cur_bbox;
                    self.local_lights(node, &b)?;
                }
                let scale = self.atom_opacity;
                self.lights_packet(node, fov, scale)?;
                setup = Some(Setup {
                    w2m: self.st.w2m,
                    lighting: self.st.lighting,
                    light_scale: self.st.global_light_scale,
                    local_lights: self.st.apply_local_lights,
                    kicks: self.take(),
                });
            }
            let (fog, detail) = (self.st.fog_enable, self.st.apply_detail);
            self.tr(6, None);
            self.tr(7, None);
            self.vu_update(&v)?;
            let kicks = self.take();
            self.recs.push(Rec::Visual {
                index: vi as i32,
                state: 1,
                fog,
                range,
                detail,
                setup,
                kicks,
            });
        }
        self.first_vis = true;
        Ok(())
    }

    /// `CAlpha::Render` over the kept visuals, in the order kept.
    fn alpha_pass(&mut self) -> R<()> {
        self.ztest(); // AlphaEnable(true)
        self.st.apply_multipass = true;
        self.landmark_enable(false);
        let kept = std::mem::take(&mut self.alpha);
        for d in kept {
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
            let setup = self.take();
            let (w2m, local) = (self.st.w2m, self.st.apply_local_lights);
            self.vu_update(&d.vis.borrow())?;
            let kicks = self.take();
            self.recs.push(Rec::Alpha {
                atom: d.atom_index,
                node: d.node.name.clone(),
                index: d.vis_index,
                fog: d.fog,
                lighting: d.lighting,
                vid: d.vid,
                matrix: d.m,
                w2m,
                local_lights: local,
                setup,
                kicks,
            });
            self.st.vids.pop();
        }
        self.st.global_light_scale = 1.0;
        self.st.add_color = [0.0; 3];
        self.ztest(); // AlphaEnable(false)
        Ok(())
    }
}

/// A light of the world's list (`CWorld::GenerateLightList`): its place in the world, its
/// ranges and colour, its switch and regions.
#[derive(Clone, Debug)]
struct WLight {
    pos: [f32; 3],
    max_range: f32,
    max_sq: f32,
    min: f32,
    diffuse: Option<[f32; 3]>,
    active: bool,
    region: u32,
}

/// The grid's lights: each cell's list (`m_lightList`), the cells' size and counts.
#[derive(Clone, Debug, Default)]
pub struct LightGrid {
    lights: Vec<WLight>,
    cells: Vec<Vec<usize>>,
    cx: i32,
    cy: i32,
    inv: f32,
}

/// C's float-to-int conversion as the host's `cvttss2si` gives it: out of range (or NaN)
/// the integer indefinite, `i32::MIN`.
fn cvtt(f: f32) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `GridCellIndex(v, origin 0, inv, n)`: a ten-thousandth in, held inside the grid.
fn grid_cell_index(v: f32, inv: f32, n: i32) -> i32 {
    let i = cvtt(inv * (0.0001 + (v - 0.0)));
    i.max(0).min(n - 1)
}

/// `CGrid::gridGetGridXandZIndex`: truncated on VU0 (saturating), held inside the grid.
fn grid_xz(g: &LightGrid, x: f32, z: f32) -> (i32, i32) {
    let ftoi = |f: f32| -> i32 {
        let u = f.to_bits();
        if u & 0x7F80_0000 >= 0x4F00_0000 {
            if u & 0x8000_0000 != 0 { i32::MIN } else { i32::MAX }
        } else {
            f as i32
        }
    };
    let (a, b) = (ftoi(g.inv * (x - 0.0)), ftoi(g.inv * (z - 0.0)));
    let ix = if a < 0 { 0 } else { a }.min(g.cx - 1);
    let iz = if b < 0 { 0 } else { b }.min(g.cy - 1);
    (ix, iz)
}

impl LightGrid {
    /// `LightList_Search(world)` (each light at the list's front, the cells left out) and
    /// `GenerateLightList`: each light placed in the world (`TransformToWorld`) and listed in
    /// every cell its range covers in x/z (`SetTraversalBoundary` of two points: the box of
    /// cells, each cell's atom once), the cells inactive skipped.
    pub fn new(world: &World) -> LightGrid {
        let (dim, cx, cy) = world.grid;
        let mut g = LightGrid {
            lights: vec![],
            cells: vec![vec![]; (cx.max(0) * cy.max(0)) as usize],
            cx,
            cy,
            inv: 1.0 / dim,
        };
        fn search(n: &Node, path: &mut Vec<M44>, out: &mut Vec<WLight>) {
            if n.ty() == 10 {
                return;
            }
            path.push(n.matrix());
            if n.ty() == 8
                && let Some(l) = &n.light
            {
                let mut p = [0.0f32; 3];
                for m in path.iter().rev() {
                    p = vu0::transform3(m, &p);
                }
                out.insert(
                    0,
                    WLight {
                        pos: p,
                        max_range: l.max_range_sq.sqrt(),
                        max_sq: l.max_range_sq,
                        min: l.min_range,
                        diffuse: l.diffuse,
                        active: n.flags() & F_ACTIVE != 0,
                        region: n.region_mask,
                    },
                );
            }
            for c in &n.children {
                search(c, path, out);
            }
            path.pop();
        }
        for c in &world.tree.children {
            search(c, &mut vec![], &mut g.lights);
        }
        let active: Vec<bool> = world
            .tree
            .children
            .iter()
            .filter(|n| n.ty() == 10)
            .map(|n| n.flags() & F_ACTIVE != 0)
            .collect();
        for (k, l) in g.lights.iter().enumerate() {
            let (r, p) = (l.max_range, l.pos);
            let pts = [[p[0] - r, p[2] - r], [p[0] + r, p[2] + r]];
            let (mut ix, mut iz) = (grid_cell_index(pts[0][0], g.inv, cx), grid_cell_index(pts[0][1], g.inv, cy));
            let (mut ixb, mut izb) = (ix, iz);
            for q in &pts {
                let (x, z) = (grid_cell_index(q[0], g.inv, cx), grid_cell_index(q[1], g.inv, cy));
                ix = ix.min(x);
                iz = iz.min(z);
                ixb = ixb.max(x);
                izb = izb.max(z);
            }
            for x in ix..=ixb {
                for z in iz..=izb {
                    let c = (x + z * cx) as usize;
                    if active.get(c).copied().unwrap_or(false) {
                        g.cells[c].push(k);
                    }
                }
            }
        }
        g
    }
}

impl LightGrid {
    /// (lane sense2) `CWorld::GetLightIntensity(p, radius, flags)` (node_world.cpp): the ambient
    /// (unless flag 2), the three global colours times 0.999999 (unless 1) -- `global`: m_gLight's 28
    /// words, directions, colours, ambient -- and the point's grid cell's active lights the radius
    /// reaches (unless 4): full within a light's minimum range, falling to its maximum; as a
    /// luminance (0.4901, 0.4657, 0.0441). Err: a reached light without a `diffuse` key (CLight::Read's
    /// stack leftovers).
    pub fn intensity(&self, global: &[f32; 28], p: [f32; 3], radius: f32, flags: u32) -> Result<f32, &'static str> {
        let mut c = [0f32; 3];
        if flags & 2 == 0 {
            for i in 0..3 {
                c[i] += global[24 + i];
            }
        }
        if flags & 1 == 0 {
            let k = 0.999999f32;
            for j in 0..3 {
                for i in 0..3 {
                    c[i] += global[12 + 4 * j + i] * k;
                }
            }
        }
        if flags & 4 == 0 && self.cx > 0 && self.cy > 0 {
            let ix = grid_cell_index(p[0], self.inv, self.cx);
            let iz = grid_cell_index(p[2], self.inv, self.cy);
            let r2 = radius * radius;
            for &k in self.cells.get((ix + iz * self.cx) as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
                let l = &self.lights[k];
                if !l.active {
                    continue;
                }
                let d = [l.pos[0] - p[0], l.pos[1] - p[1], l.pos[2] - p[2]];
                let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if dist < r2 + l.max_sq && dist < l.max_sq {
                    let min_sq = l.min * l.min;
                    let k = if dist <= min_sq { 1.0 } else { 1.0 / (l.max_sq - min_sq) * (l.max_sq - dist) };
                    let df = l.diffuse.ok_or("a light without its diffuse key")?;
                    for i in 0..3 {
                        c[i] += df[i] * k;
                    }
                }
            }
        }
        Ok(0.4901 * c[0] + 0.4657 * c[1] + 0.0441 * c[2])
    }
}

/// `SpanMeets(v, r, lo, hi)`.
fn span_meets(v: f32, r: f32, lo: f32, hi: f32) -> bool {
    !(v + r < lo) && v - r <= hi
}

impl<'a> Frame<'a> {
    /// `BuildNodeLocalLightList(node)`: the node's box into the world (its two corners put in
    /// order under a matrix of unit scale, its eight corners' box under any other); the cells
    /// it spans row by row (`SetCellBoundary` / `GetNextCell`); each cell's active lights not
    /// yet taken for this node, of no region the node is in, whose sphere meets the box, into
    /// the model's frame and added (`AddLocalLight`) -- ten at most.
    fn local_lights(&mut self, node: &Node, bbox: &[f32; 6]) -> R<()> {
        if self.grid.is_none() {
            self.grid = Some(LightGrid::new(self.world));
        }
        let g = self.grid.as_ref().unwrap();
        self.st.local_light_cnt = 0;
        self.st.local_buf.clear();
        let m = self.st.m2w;
        let w = |i: usize| m[i].to_bits();
        let scales = w(0) != 0x3F80_0000 || w(5) != 0x3F80_0000 || w(10) != 0x3F80_0000;
        let bx = if !scales {
            let a = vu0::transform3(&m, &[bbox[0], bbox[1], bbox[2]]);
            let b = vu0::transform3(&m, &[bbox[3], bbox[4], bbox[5]]);
            let mut bx = [a[0], a[1], a[2], b[0], b[1], b[2]];
            for k in 0..3 {
                if bx[k] > bx[k + 3] {
                    bx.swap(k, k + 3);
                }
            }
            bx
        } else {
            let c = corners(bbox).map(|p| vu0::transform3(&m, &[p[0], p[1], p[2]]));
            let mut bx = [c[0][0], c[0][1], c[0][2], c[0][0], c[0][1], c[0][2]];
            for p in &c[1..] {
                for k in 0..3 {
                    bx[k] = if p[k] <= bx[k] { p[k] } else { bx[k] };
                }
                for k in 0..3 {
                    bx[k + 3] = if p[k] >= bx[k + 3] { p[k] } else { bx[k + 3] };
                }
            }
            bx
        };
        let (x0, z0) = grid_xz(g, bx[0], bx[2]);
        let (x1, z1) = grid_xz(g, bx[3], bx[5]);
        let mut taken = std::collections::HashSet::new();
        let mut z = z0;
        while z <= z1 {
            let mut x = x0;
            while x <= x1 {
                let c = (x.max(0).min(g.cx - 1) + z.max(0).min(g.cy - 1) * g.cx) as usize;
                for &k in &g.cells[c] {
                    if self.st.local_light_cnt >= 10 {
                        continue;
                    }
                    let l = &g.lights[k];
                    if !l.active || !taken.insert(k) || l.region & node.region_mask != 0 {
                        continue;
                    }
                    let p = l.pos;
                    let meets = span_meets(p[0], l.max_range, bx[0], bx[3])
                        && span_meets(p[1], l.max_range, bx[1], bx[4])
                        && span_meets(p[2], l.max_range, bx[2], bx[5]);
                    if meets {
                        let local = vu0::transform3(&self.st.w2m, &p);
                        let d = l
                            .diffuse
                            .ok_or("a local light whose diffuse key is missing (the read's stack leftovers)")?;
                        let min2 = l.min * l.min;
                        self.st.local_buf.push([local[0], local[1], local[2], l.max_sq]);
                        self.st.local_buf.push([d[0], d[1], d[2], 1.0 / (l.max_sq - min2)]);
                        self.st.local_light_cnt += 1;
                    }
                }
                x += 1;
            }
            z += 1;
        }
        Ok(())
    }
}
