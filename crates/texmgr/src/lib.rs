//! The texture manager, written from the decomp's `gamez/ztex/ztex_manager.cpp` (CTexManager,
//! CGSTexBuffer, CDynTexList, refLoadImage, CTexture::UpdateTextureSelect and
//! MIPUpdateTextureSelects) and the places that drive it at a world's load (`Apps/FTS/database.cpp`
//! LoadWorld, `CTexManager::doSetupBuffers`, `CWorld::CWorld` / `Initalize`'s shadow texture,
//! `CPipe::Flush`), held to socom2-native-port's oracle op 16.
//!
//! **What it is.** GS local memory from `zVid.textureBaseAddr` (11,200 blocks) to `textureEndAddr`
//! (16,384) holds the textures the game loads per frame. It is cut into *buffers* by fractions
//! (`TexBufParams`, dyntex.rdr's `boundaries`); each buffer keeps a dynamic list of texture handles
//! and palettes. `Load` places them one after another from the buffer's start (palettes first) and
//! builds a DMA chain -- per item a cnt tag with BITBLTBUF/TRXPOS/TRXREG/TRXDIR and an IMAGE GIF
//! tag, then a ref tag at the item's pixels -- ended by an end tag with TEXFLUSH; `UpdateTextureSelects`
//! (the FIFO interrupt's signal) rewrites each texture's TEX0 (TBP0, CBP) and its mip parents'
//! MIPTBP registers to the new places. The render pipe (`CPipe::RenderWorld`) issues `FIFO_Load(buf)`
//! (`Load(false)` at once, the chain sent when the GS reaches the marker) and `FIFO_Signal(buf)`
//! (the selects rewritten when the GS reaches it).
//!
//! **Shared state.** A texture or palette in two buffers (a phase's B1 and B2 both take its
//! libraries) is ONE object: its GS address is whichever buffer placed it last, and a select is
//! rewritten in place. Here textures and palettes live in one table each ([`TexId`], [`PalId`]) and the
//! buffers hold ids, so the order of the calls matters exactly as in the game.
//!
//! **Where the game reads what nothing wrote, this refuses ([`Refused`])**: a palette whose Read
//! failed (its id is the `m_palId` counter's, the history of every palette made); a handle's
//! `m_gsAddr` read before any Hookup or UpdateTextureSelects wrote it, by a texture that has mip
//! parents to move (the handle's constructor leaves it as the heap had it); a light map with no
//! specular map (LoadWorld adds the null handle); a phase-1 library (its buffer is the default one,
//! buffer 0, which outlives the world: its list is the previous worlds' too); a palettized texture of
//! no library (FindPalette reads its null library's name).
//!
//! **Not modelled**: what a frame adds (the alpha pass's list, decals, particles, the light map and
//! overlay the pipe adds to the alpha buffer), character sets' own buffers (none at a LoadWorld:
//! the common set has no buffer), the menu/cinematic states' buffers, `Load(true)`'s DMA wait.

use gamez::world::Assets;

/// A texture: an index into [`TexManager::tex`] (the libraries' textures in `CAssetMgr::m_assets`
/// order, each library's in its `m_textures` order, then the handles no library holds: the world's
/// shadow texture).
pub type TexId = usize;
/// A palette: an index into [`TexManager::pal`] (the libraries' `m_palettes`, in order).
pub type PalId = usize;

/// Why the game cannot be followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused(pub &'static str);

/// `zVid_Init`'s `textureBaseAddr` / `textureEndAddr` (zvid_init.cpp), which `CTexture::Init` copies
/// into `CTexture::m_baseAddress` / `m_endAddress`: GS blocks (64 words).
pub const BASE_ADDRESS: u32 = gamez::world::TEXTURE_BASE;
pub const END_ADDRESS: u32 = 16384;
/// `CTexManager`'s constructor's TexBufParams (kept when no dyntex.rdr is found).
pub const DEFAULT_PARAMS: [f32; 4] = [0.2, 0.6, 0.4, 0.8];

/// A texture's state (CTexture, the fields the manager reads and writes).
#[derive(Clone, Debug, PartialEq)]
pub struct Tex {
    /// (library, index in its `m_textures`); None for the shadow texture.
    pub lib: Option<(usize, usize)>,
    pub name: Vec<u8>,
    pub width: u16,
    pub height: u16,
    /// `m_size`: the pixels' bytes (0 for the shadow texture, whose `m_size` nothing writes: it is
    /// never read, the texture having no pixels).
    pub size: u32,
    pub format: u16,
    pub gs_words: u32,
    /// `m_gsaddr`: the GS block it is (last) placed at.
    pub gsaddr: u32,
    pub tex0: u64,
    pub mip1: Option<u64>,
    pub mip2: Option<u64>,
    pub palettized: bool,
    pub mip_child: bool,
    /// `m_palID`: TEX0's CBP as read.
    pub pal_id: u32,
    /// `m_buffer` non-null: a load sends its pixels.
    pub has_pixels: bool,
    /// `m_palette` (FindPalette hooked it up).
    pub palette: Option<PalId>,
    /// `m_reverse_miplist`: the textures whose MIPTBP registers point at this one, as each Hookup of
    /// a buffer holding both listed them (duplicates kept: a second Hookup lists them again).
    pub reverse: Vec<TexId>,
    /// Its handle's `m_gsAddr` (one handle per texture), None until a Hookup or a select update
    /// writes it.
    pub handle_gs: Option<u32>,
}

/// A palette's state (CTexPalette).
#[derive(Clone, Debug, PartialEq)]
pub struct Pal {
    pub lib: (usize, usize),
    pub gsaddr: u32,
    pub id: u32,
    pub size: u16,
    pub format: u8,
}

/// What a ref tag points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Data {
    Texture(TexId),
    Palette(PalId),
}

/// A ref tag of a chain: at quadword `at`, `qwc` quadwords from `offset` bytes into the item's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    pub at: usize,
    pub qwc: u32,
    pub data: Data,
    pub offset: u32,
}

/// A load chain as MakeChain builds it: its quadwords (each ref tag's address word 0: it is the
/// host's pointer to the data) and its refs.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Chain {
    pub raw: Vec<[u32; 4]>,
    pub refs: Vec<Ref>,
}

/// A buffer (CGSTexBuffer).
#[derive(Clone, Debug, PartialEq)]
pub struct Buffer {
    pub name: String,
    pub check_overflow: bool,
    pub start: u32,
    pub next: u32,
    pub end: u32,
    /// `m_assetLib`: the library last added whole (`Add(CAssetLib *)`).
    pub lib: Option<usize>,
    /// `m_chainp`: the chain built, until something drops it.
    pub chain: Option<Chain>,
    /// `m_pktbuf` has storage (the FIFO interrupt sends a chain only then).
    pub storage: bool,
    pub pals: Vec<PalId>,
    pub texs: Vec<TexId>,
}

impl Buffer {
    fn new(name: String) -> Buffer {
        Buffer {
            name,
            check_overflow: true,
            start: 0,
            next: 0,
            end: 0,
            lib: None,
            chain: None,
            storage: false,
            pals: vec![],
            texs: vec![],
        }
    }
}

/// `CTexManager::m_texmanager` and the textures and palettes it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct TexManager {
    pub base: u32,
    pub end: u32,
    pub params: [f32; 4],
    /// `TexPhase[19][3]`: each render phase's buffer indices (0, the default buffer, where unset).
    pub phase: [[i32; 3]; 19],
    pub buffers: Vec<Buffer>,
    pub tex: Vec<Tex>,
    pub pal: Vec<Pal>,
    lib_tex: Vec<usize>,
    lib_pal: Vec<usize>,
    /// `CVisual::m_lightMapTexture`: LoadWorld's last autoloaded texture named "*light_map*"
    /// (RenderWorld adds it to the alpha buffer each frame).
    pub light_map: Option<TexId>,
    /// `CVisual::m_specMapTexture` as LoadWorld added it with the light map (none without one).
    pub spec_map: Option<TexId>,
    /// `CWorld::m_TextureCharacterCommon` past LoadWorld's light and specular maps: what
    /// `AddTextureAssetCharacterAll` added since (OpenDecals: the "PERSON" decals' textures).
    pub char_common: Vec<TexId>,
    /// `CWorld::m_TextureDecals` (`AddTextureAssetDecals`: OpenDecals' other materials' textures,
    /// each once).
    pub decals: Vec<TexId>,
    /// The pipe's overlay (`CPipe::m_overlay`) as RenderWorld's frame finds it: tick state, set by
    /// the caller (the record's `[ms] O`).
    pub overlay: Option<TexId>,
    /// The particles' texture list (`func_00324A60`, Particle::AddDynTexture's): tick state, set by
    /// the caller (the record's `[ms] P`).
    pub particles: Vec<TexId>,
}

/// One texture command (what op 16 and the render pipe issue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// `Load(false)`: FIFO_Load's.
    Load(usize),
    /// `UpdateTextureSelects`: the FIFO interrupt's for a signal.
    Signal(usize),
    /// `Hookup(m_assetLib)`.
    Hookup(usize),
    /// `RelocateAll`.
    Relocate(usize),
}

/// A MIPTBP register's three TBPn fields (bits 0, 20, 40; 14 bits each).
const MIP_TBP: [u32; 3] = [0, 20, 40];

fn field(v: u64, at: u32) -> u32 {
    (v >> at & 0x3FFF) as u32
}
fn set_field(v: u64, at: u32, x: u32) -> u64 {
    v & !(0x3FFFu64 << at) | ((x & 0x3FFF) as u64) << at
}

/// `po2`: the power of two a size rounds up to, as its exponent, 1 (2) to 10 (1024).
fn po2(n: u32) -> u32 {
    let mut e = 1;
    while e < 10 && (1u32 << e) < n {
        e += 1;
    }
    e
}

impl TexManager {
    /// The manager as a world's load leaves it: `COurGame::StartEngine`'s default buffer,
    /// `doSetupBuffers` (with dyntex.rdr's `boundaries.x` when the reader archives hold one: oracle
    /// op 14's environment registers no map archive, so `None`), the world's shadow texture on the
    /// shadow buffer (`CWorld::Initalize`), LoadWorld's walk of the asset list (each library given to
    /// its render phase's buffers and hooked up), the light and specular maps on the common
    /// buffers, and `CPipe::Flush` emptying the two alpha buffers.
    pub fn new(assets: &Assets, boundaries: Option<f32>) -> Result<TexManager, Refused> {
        let mut m = TexManager {
            base: BASE_ADDRESS,
            end: END_ADDRESS,
            params: DEFAULT_PARAMS,
            phase: [[0; 3]; 19],
            buffers: vec![],
            tex: vec![],
            pal: vec![],
            lib_tex: vec![],
            lib_pal: vec![],
            light_map: None,
            spec_map: None,
            char_common: vec![],
            decals: vec![],
            overlay: None,
            particles: vec![],
        };
        for (l, lib) in assets.libs.iter().enumerate() {
            m.lib_tex.push(m.tex.len());
            for (i, (t, name)) in lib.texdata.iter().zip(&lib.textures).enumerate() {
                m.tex.push(Tex {
                    lib: Some((l, i)),
                    name: name.clone(),
                    width: t.width,
                    height: t.height,
                    size: t.size,
                    format: t.format,
                    gs_words: t.gs_words as u32,
                    gsaddr: t.gsaddr,
                    tex0: t.tex0,
                    mip1: t.mip1,
                    mip2: t.mip2,
                    palettized: t.palettized,
                    mip_child: t.mip_child,
                    pal_id: t.pal_id as u32,
                    has_pixels: true,
                    palette: None,
                    reverse: vec![],
                    handle_gs: None,
                });
            }
            m.lib_pal.push(m.pal.len());
            for (i, p) in lib.paldata.iter().enumerate() {
                let p = p
                    .as_ref()
                    .ok_or(Refused("a palette's Read failed: its id is the m_palId counter's"))?;
                m.pal.push(Pal {
                    lib: (l, i),
                    gsaddr: p.gsaddr,
                    id: p.id,
                    size: p.size,
                    format: p.format,
                });
            }
        }

        // COurGame::StartEngine: the default buffer
        m.add_buffer("default".into(), 0.0, 1.0);
        // CCoreState::Load: doSetupBuffers
        m.setup_buffers(boundaries);
        // the world's constructor: its shadow texture loaded at the texture base (LoadGS with no
        // pixels, SetupSpecialTextures' select); Initalize: its handle on the shadow buffer
        let shadow = m.tex.len();
        let gsaddr = (m.base | 0x8000_0000) & 0x3FFF;
        let (w, h, psm) = (256u32, 256u32, 2u32);
        let tbw = if w > 64 { w / 64 } else { 1 };
        m.tex.push(Tex {
            lib: None,
            name: b"ShadowX_0".to_vec(),
            width: w as u16,
            height: h as u16,
            size: 0,
            format: psm as u16,
            gs_words: 0, // LoadGS returns Compute64WordMemoryUsage's count; nothing stores it
            gsaddr,
            tex0: gsaddr as u64 | (tbw as u64) << 14 | (psm as u64) << 20 | (po2(w) as u64) << 26 | (po2(h) as u64) << 30 | 1 << 34,
            mip1: None,
            mip2: None,
            palettized: false,
            mip_child: false,
            pal_id: 0,
            has_pixels: false,
            palette: None,
            reverse: vec![],
            handle_gs: None,
        });
        let b = m.phase_buf(15, 0);
        m.dyn_add_tex(b, shadow, true);
        m.buffers[b].chain = None;

        // LoadWorld: each library to its phase's buffers
        let mut light = None;
        let mut spec = None;
        for (l, lib) in assets.libs.iter().enumerate() {
            let has = |n: &[u8], s: &[u8]| n.windows(s.len()).any(|w| w == s);
            let al = |m: &mut TexManager, p: usize, i: usize| {
                let b = m.phase_buf(p, i);
                m.buffer_add_lib(b, l);
                b
            };
            if has(&lib.name, b"font") {
                let b = al(&mut m, 0, 0);
                m.hookup(b, Some(l))?;
                let b = al(&mut m, 14, 0);
                m.hookup(b, Some(l))?;
                al(&mut m, 12, 0);
                al(&mut m, 12, 1);
                continue;
            }
            if !lib.autoload {
                continue;
            }
            match lib.phase {
                0 => {
                    let b = al(&mut m, 0, 0);
                    m.hookup(b, Some(l))?;
                }
                1 => {
                    return Err(Refused(
                        "a phase-1 library: its buffer is the default one, which outlives the world",
                    ));
                }
                12 | 13 | 11 | 2 => {
                    let p = lib.phase as usize;
                    let b0 = al(&mut m, p, 0);
                    let b1 = al(&mut m, p, 1);
                    m.hookup(b0, Some(l))?;
                    m.hookup(b1, Some(l))?;
                }
                14 => {
                    let b = al(&mut m, 14, 0);
                    m.hookup(b, Some(l))?;
                }
                3..=10 | 16 | 17 => {
                    let p = if lib.phase == 17 { 17 } else { 16 };
                    let mut bs = [0; 3];
                    for (i, b) in bs.iter_mut().enumerate() {
                        *b = al(&mut m, p, i);
                        m.buffers[*b].check_overflow = false;
                    }
                    for b in bs {
                        m.hookup(b, Some(l))?;
                    }
                }
                _ => {}
            }
            for (i, name) in lib.textures.iter().enumerate() {
                if has(name, b"map") {
                    if has(name, b"light_map") {
                        light = Some(m.lib_tex[l] + i);
                    }
                    if has(name, b"specular_map") {
                        spec = Some(m.lib_tex[l] + i);
                    }
                }
            }
        }
        m.light_map = light;
        if let Some(light) = light {
            let spec = spec.ok_or(Refused("a light map with no specular map: LoadWorld adds the null handle"))?;
            m.spec_map = Some(spec);
            for t in [light, spec] {
                for i in 0..2 {
                    let b = m.phase_buf(2, i);
                    m.dyn_add_tex(b, t, true);
                    m.buffers[b].chain = None;
                }
            }
        }
        // CPipe::Flush: the alpha buffers' lists, chains and packet storage given up
        for i in 0..2 {
            let b = m.phase_buf(11, i);
            let buf = &mut m.buffers[b];
            buf.texs.clear();
            buf.pals.clear();
            buf.chain = None;
            buf.storage = false;
        }
        Ok(m)
    }

    /// A library loaded after the manager was made (the front end's `GetLoadedLibRef`s): its
    /// textures and palettes appended to the tables (after the shadow texture). `Refused` as `new`
    /// for a palette whose Read failed.
    pub fn add_lib(&mut self, assets: &Assets, l: usize) -> Result<(), Refused> {
        if l != self.lib_tex.len() {
            return Err(Refused("libraries are added in the asset list's order"));
        }
        let lib = &assets.libs[l];
        self.lib_tex.push(self.tex.len());
        for (i, (t, name)) in lib.texdata.iter().zip(&lib.textures).enumerate() {
            self.tex.push(Tex {
                lib: Some((l, i)),
                name: name.clone(),
                width: t.width,
                height: t.height,
                size: t.size,
                format: t.format,
                gs_words: t.gs_words as u32,
                gsaddr: t.gsaddr,
                tex0: t.tex0,
                mip1: t.mip1,
                mip2: t.mip2,
                palettized: t.palettized,
                mip_child: t.mip_child,
                pal_id: t.pal_id as u32,
                has_pixels: true,
                palette: None,
                reverse: vec![],
                handle_gs: None,
            });
        }
        self.lib_pal.push(self.pal.len());
        for (i, p) in lib.paldata.iter().enumerate() {
            let p = p
                .as_ref()
                .ok_or(Refused("a palette's Read failed: its id is the m_palId counter's"))?;
            self.pal.push(Pal {
                lib: (l, i),
                gsaddr: p.gsaddr,
                id: p.id,
                size: p.size,
                format: p.format,
            });
        }
        Ok(())
    }

    /// zui.cpp's `HookupLib(lib)`: a buffer of its own on the stack -- the library's palettes, then its
    /// handles (each with its linked palette) -- hooked up with no library, then dropped: the handles'
    /// addresses and the palettes' links are what stays.
    pub fn hookup_lib(&mut self, l: usize) -> Result<(), Refused> {
        self.buffers.push(Buffer::new(String::new()));
        let b = self.buffers.len() - 1;
        let (p0, p1) = (self.lib_pal[l], self.lib_pal.get(l + 1).copied().unwrap_or(self.pal.len()));
        for p in p0..p1 {
            self.dyn_add_pal(b, p, true);
        }
        let (t0, t1) = (self.lib_tex[l], self.lib_tex.get(l + 1).copied().unwrap_or(self.tex.len()));
        for t in t0..t1 {
            if self.tex[t].lib != Some((l, t - t0)) {
                break;
            }
            self.dyn_add_tex(b, t, true);
        }
        let r = self.hookup(b, None);
        self.buffers.pop();
        r
    }

    /// `CAssetList::GetTexHandle(name)`: the first library's texture of that name, any case.
    pub fn handle(&self, name: &[u8]) -> Option<TexId> {
        (0..self.lib_tex.len()).find_map(|l| {
            let (t0, t1) = (self.lib_tex[l], self.lib_tex.get(l + 1).copied().unwrap_or(self.tex.len()));
            (t0..t1).find(|&t| self.tex[t].lib.is_some_and(|x| x.0 == l) && self.tex[t].name.eq_ignore_ascii_case(name))
        })
    }

    /// `CDynTexList::Clear` on a buffer, its chain dropped.
    pub fn clear_list(&mut self, b: usize) {
        self.buffers[b].texs.clear();
        self.buffers[b].pals.clear();
        self.buffers[b].chain = None;
    }

    /// How many libraries the tables were made from.
    pub fn lib_count(&self) -> usize {
        self.lib_tex.len()
    }

    /// A library's texture.
    pub fn texture(&self, lib: usize, index: usize) -> Option<TexId> {
        let t = self.lib_tex.get(lib)? + index;
        (self.tex.get(t)?.lib == Some((lib, index))).then_some(t)
    }

    /// A library's palette.
    pub fn palette(&self, lib: usize, index: usize) -> Option<PalId> {
        let p = self.lib_pal.get(lib)? + index;
        (self.pal.get(p)?.lib == (lib, index)).then_some(p)
    }

    /// `TexPhase[phase][i]`'s buffer.
    pub fn phase_buf(&self, phase: usize, i: usize) -> usize {
        self.phase[phase][i] as usize
    }

    /// `CGSTexBuffer::Setup(float, float)`: the buffer between two fractions of the texture memory
    /// (the port's single-precision arithmetic, truncated).
    pub fn setup(&mut self, b: usize, start: f32, end: f32) -> u32 {
        let size = self.end.wrapping_sub(self.base);
        let s = (self.base as f32 + start * size as f32) as u32;
        let e = (self.base as f32 + end * size as f32 - 1.0f32) as u32;
        let buf = &mut self.buffers[b];
        if buf.start != s || buf.end != e {
            buf.next = s;
            buf.start = s;
            buf.end = e;
            buf.chain = None;
        }
        buf.end
    }

    /// `doAddBuffer`.
    /// `doAddBuffer(name, start, end)`: a buffer over the fractions of texture memory, its index.
    pub fn add_buffer(&mut self, name: String, start: f32, end: f32) -> i32 {
        self.buffers.push(Buffer::new(name));
        let b = self.buffers.len() - 1;
        self.setup(b, start, end);
        b as i32
    }

    /// `doSetupBuffers`.
    fn setup_buffers(&mut self, boundaries: Option<f32>) {
        if let Some(x) = boundaries {
            let p = &mut self.params;
            p[0] = x;
            p[1] = x + 0.5f32 * (1.0f32 - x);
            p[2] = p[0] + 0.5f32 * (p[1] - p[0]);
            p[3] = p[1] + 0.5f32 * (1.0f32 - p[1]);
        }
        let p = self.params;
        self.phase[15][0] = self.add_buffer("TexShadow:A".into(), 0.0, p[0]);
        for i in 12..=13 {
            self.phase[i][0] = self.add_buffer(format!("TexHUD{}:B1", i - 12), p[0], p[1]);
            self.phase[i][1] = self.add_buffer(format!("TexHUD{}:B2", i - 12), p[1], 1.0);
        }
        self.phase[14][0] = self.add_buffer("TexHUDSmall:A".into(), 0.0, p[0]);
        self.phase[2][0] = self.add_buffer("TexCommonCS:B1".into(), p[0], p[1]);
        self.phase[2][1] = self.add_buffer("TexCommonCS:B2".into(), p[1], 1.0);
        self.phase[11][0] = self.add_buffer("TexAlpha:B1".into(), p[0], p[1]);
        self.phase[11][1] = self.add_buffer("TexAlpha:B2".into(), p[1], 1.0);
        self.phase[0][0] = self.add_buffer("TexWorld:B".into(), p[0], 1.0);
        for (ph, tag) in [(16, "CS"), (17, "NS")] {
            for i in 0..3 {
                self.phase[ph][i] = self.add_buffer(format!("TexCustom{tag}:{i}"), 0.0, 0.001);
            }
        }
        self.phase[18][0] = self.add_buffer("Subtitles".into(), 0.0, 1.0);
    }

    /// `CDynTexList::Add(CTexHandle *, b)`: listed unless b and its texture is there; its palette
    /// after it.
    fn dyn_add_tex(&mut self, b: usize, t: TexId, dedup: bool) {
        if dedup && self.buffers[b].texs.contains(&t) {
            return;
        }
        self.buffers[b].texs.push(t);
        if let Some(p) = self.tex[t].palette {
            self.dyn_add_pal(b, p, dedup);
        }
    }

    /// `CDynTexList::Add(CTexPalette *, b)`.
    fn dyn_add_pal(&mut self, b: usize, p: PalId, dedup: bool) {
        if dedup && self.buffers[b].pals.contains(&p) {
            return;
        }
        self.buffers[b].pals.push(p);
    }

    /// A frame's `CDynTexList` built as the render pipe builds the alpha pass's (`CPipe::RenderVisual`'s
    /// `Add(&vis->m_dynTexList)` and `Add(material texture, true)`): each texture once, its palette
    /// (the one a Hookup linked) after it, each palette once.
    pub fn dyn_list(&self, texs: &[TexId]) -> (Vec<TexId>, Vec<PalId>) {
        let (mut t, mut p) = (vec![], vec![]);
        for &x in texs {
            if t.contains(&x) {
                continue;
            }
            t.push(x);
            if let Some(q) = self.tex[x].palette
                && !p.contains(&q)
            {
                p.push(q);
            }
        }
        (t, p)
    }

    /// `CAssetList::FindMipLevel(19, t)`: the first texture of any library whose mip parents list `t`.
    fn find_mip_level(&self, t: TexId) -> Option<TexId> {
        (0..self.tex.len()).find(|&x| self.tex[x].lib.is_some() && self.tex[x].reverse.contains(&t))
    }

    /// A visual's `m_dynTexList` after `CAssetMgr::AddMipLevels(list, 19)` (GenerateLightList's, for
    /// a transparent visual of the world's tree): for each handle, as the list grows, the chain of its
    /// mip levels added (each once).
    pub fn with_mip_levels(&self, texs: &[TexId]) -> Vec<TexId> {
        let mut l: Vec<TexId> = vec![];
        for &t in texs {
            if !l.contains(&t) {
                l.push(t);
            }
        }
        let mut i = 0;
        while i < l.len() {
            let mut h = l[i];
            loop {
                if self.tex[h].mip1.is_none() {
                    break;
                }
                match self.find_mip_level(h) {
                    Some(x) => {
                        if !l.contains(&x) {
                            l.push(x);
                        }
                        h = x;
                    }
                    None => break,
                }
            }
            i += 1;
        }
        l
    }

    /// `CGSTexBuffer::SetDynTexList(list)`: the buffer's list emptied, the other's handles then its
    /// palettes added (each once, a handle's palette after it), the chain dropped.
    pub fn set_dyn_list(&mut self, b: usize, texs: &[TexId], pals: &[PalId]) {
        self.buffers[b].texs.clear();
        self.buffers[b].pals.clear();
        for &t in texs {
            self.dyn_add_tex(b, t, true);
        }
        for &q in pals {
            self.dyn_add_pal(b, q, true);
        }
        self.buffers[b].chain = None;
    }

    /// RenderWorld's `AddDynTex(buffer, tex)`: the handle (and its palette) listed once, the chain
    /// dropped.
    pub fn add_dyn_tex(&mut self, b: usize, t: TexId) {
        self.dyn_add_tex(b, t, true);
        self.buffers[b].chain = None;
    }

    /// `CGSTexBuffer::Add(CTexList *, b)` (the world's decal textures, the particles' list): each
    /// handle and its palette added, the chain dropped after each.
    pub fn add_tex_list(&mut self, b: usize, texs: &[TexId], dedup: bool) {
        for &t in texs {
            self.dyn_add_tex(b, t, dedup);
            self.buffers[b].chain = None;
            if let Some(q) = self.tex[t].palette {
                self.dyn_add_pal(b, q, dedup);
                self.buffers[b].chain = None;
            }
        }
    }

    /// `CGSTexBuffer::Add(CAssetLib *, true)`: the library's handles, then (a copy of) its palettes,
    /// the chain dropped after each.
    fn buffer_add_lib(&mut self, b: usize, l: usize) {
        self.buffers[b].lib = Some(l);
        let (t0, t1) = (self.lib_tex[l], self.lib_tex.get(l + 1).copied().unwrap_or(self.tex.len()));
        for t in t0..t1 {
            if self.tex[t].lib.is_none() {
                break; // the shadow texture follows the last library's
            }
            self.dyn_add_tex(b, t, true);
            self.buffers[b].chain = None;
        }
        let (p0, p1) = (self.lib_pal[l], self.lib_pal.get(l + 1).copied().unwrap_or(self.pal.len()));
        for p in p0..p1 {
            self.dyn_add_pal(b, p, true);
            self.buffers[b].chain = None;
        }
    }

    /// `CTexture::FindPalette(list)`: the first palette of the id and the texture's library.
    fn find_palette(&mut self, t: TexId, list: &[PalId]) -> Result<bool, Refused> {
        let lib = self.tex[t].lib.ok_or(Refused("FindPalette on a texture of no library"))?.0;
        for &p in list {
            if self.tex[t].pal_id == self.pal[p].id && self.pal[p].lib.0 == lib {
                self.tex[t].palette = Some(p);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `CGSTexBuffer::Hookup(lib)`: each handle given its texture's address, a palettized texture's
    /// palette found (the buffer's list, the library's, then every library's -- that one added to
    /// the buffer), a mip level's parents (the buffer's textures whose MIPTBP registers hold its
    /// address) listed.
    pub fn hookup(&mut self, b: usize, lib: Option<usize>) -> Result<(), Refused> {
        for i in 0..self.buffers[b].texs.len() {
            let t = self.buffers[b].texs[i];
            self.tex[t].handle_gs = Some(self.tex[t].gsaddr);
            if self.tex[t].palettized {
                let list = self.buffers[b].pals.clone();
                let mut found = self.find_palette(t, &list)?;
                if !found {
                    found = match lib {
                        Some(l) => {
                            let list: Vec<PalId> = (self.lib_pal[l]..self.lib_pal.get(l + 1).copied().unwrap_or(self.pal.len())).collect();
                            self.find_palette(t, &list)?
                        }
                        None => false,
                    };
                    if !found {
                        for l in 0..self.lib_pal.len() {
                            let list: Vec<PalId> = (self.lib_pal[l]..self.lib_pal.get(l + 1).copied().unwrap_or(self.pal.len())).collect();
                            if self.find_palette(t, &list)? {
                                let p = self.tex[t].palette.unwrap();
                                self.dyn_add_pal(b, p, true);
                                self.buffers[b].chain = None;
                                break;
                            }
                        }
                    }
                }
            }
            if self.tex[t].mip_child {
                let addr = self.tex[t].gsaddr;
                for j in 0..self.buffers[b].texs.len() {
                    let pt = self.buffers[b].texs[j];
                    let hit = |m: Option<u64>| m.is_some_and(|v| MIP_TBP.iter().any(|&at| field(v, at) == addr));
                    let p = &self.tex[pt];
                    if hit(p.mip1) || hit(p.mip2) {
                        self.tex[t].reverse.push(pt);
                    }
                }
            }
        }
        Ok(())
    }

    /// `CGSTexBuffer::Load(false)` (FIFO_Load's): nothing listed gives no chain; else the chain built
    /// when there is none (`MakeChain`), or the textures relocated under the old one (`RelocateAll`:
    /// the chain keeps the addresses it was built with). The chain held.
    pub fn load(&mut self, b: usize) -> Option<&Chain> {
        let buf = &self.buffers[b];
        if buf.texs.is_empty() && buf.pals.is_empty() {
            return None;
        }
        if buf.chain.is_none() {
            self.buffers[b].storage = true;
            let c = self.make_chain(b);
            self.buffers[b].chain = Some(c);
        } else {
            self.relocate_all(b);
        }
        self.buffers[b].chain.as_ref()
    }

    /// `CGSTexBuffer::RelocateAll`: every palette and texture placed from the start, no overflow test.
    pub fn relocate_all(&mut self, b: usize) {
        let mut next = self.buffers[b].start;
        for &p in &self.buffers[b].pals {
            self.pal[p].gsaddr = next;
            next = next.wrapping_add((self.pal[p].size >> 8) as u32);
        }
        for &t in &self.buffers[b].texs {
            self.tex[t].gsaddr = next;
            next = next.wrapping_add(self.tex[t].gs_words);
        }
        self.buffers[b].next = next;
    }

    /// `MakeChain`: each palette and texture that fits (unless the buffer's overflow test is off)
    /// placed and its data loaded, then the end tag and TEXFLUSH.
    fn make_chain(&mut self, b: usize) -> Chain {
        let mut c = Chain::default();
        let (start, end, check) = (self.buffers[b].start, self.buffers[b].end, self.buffers[b].check_overflow);
        let mut next = start;
        for &p in &self.buffers[b].pals {
            let n = (self.pal[p].size >> 8) as u32;
            if !check || next.wrapping_add(n) < end {
                self.pal[p].gsaddr = next;
                next = next.wrapping_add(n);
                let pl = &self.pal[p];
                load_image(&mut c, pl.gsaddr, pl.format as u32, Data::Palette(p), pl.size as u32, 16, 16);
            }
        }
        for &t in &self.buffers[b].texs {
            let n = self.tex[t].gs_words;
            if !check || next.wrapping_add(n) < end {
                self.tex[t].gsaddr = next;
                next = next.wrapping_add(n);
                let tx = &self.tex[t];
                if tx.has_pixels {
                    load_image(
                        &mut c,
                        tx.gsaddr,
                        tx.format as u32,
                        Data::Texture(t),
                        tx.size,
                        tx.width as u32,
                        tx.height as u32,
                    );
                }
            }
        }
        self.buffers[b].next = next;
        c.raw.push([0x7000_0002, 0, 0, 0]);
        c.raw.push([0x8001, 0x1000_0000, 0xE, 0]);
        c.raw.push([0, 0, 0x3F, 0]);
        c
    }

    /// `CGSTexBuffer::UpdateTextureSelects` (the FIFO interrupt's for a signal): the palettes placed
    /// from the start, then each texture's handle given its new address and its selects rewritten
    /// (`CTexture::UpdateTextureSelect`). No overflow test: past the buffer's end a select points at
    /// memory no load wrote.
    pub fn update_selects(&mut self, b: usize) -> Result<(), Refused> {
        let mut next = self.buffers[b].start;
        for &p in &self.buffers[b].pals {
            self.pal[p].gsaddr = next;
            next = next.wrapping_add((self.pal[p].size >> 8) as u32);
        }
        for i in 0..self.buffers[b].texs.len() {
            let t = self.buffers[b].texs[i];
            let old = self.tex[t].handle_gs;
            self.tex[t].handle_gs = Some(next);
            next = self.update_select(t, old, next)?;
        }
        self.buffers[b].next = next;
        Ok(())
    }

    /// `CTexture::UpdateTextureSelect(old, new)`: TBP0 the new address, the mip parents' registers
    /// moved from the old to the new, CBP the palette's address; the next free address.
    fn update_select(&mut self, t: TexId, old: Option<u32>, new: u32) -> Result<u32, Refused> {
        let mut tex0 = self.tex[t].tex0;
        if field(tex0, 0) != new {
            tex0 = set_field(tex0, 0, new);
        }
        for i in 0..self.tex[t].reverse.len() {
            let old = old.ok_or(Refused("a handle's m_gsAddr read before anything wrote it"))?;
            let pt = self.tex[t].reverse[i];
            self.mip_update(pt, old, new);
        }
        if let Some(p) = self.tex[t].palette {
            let a = self.pal[p].gsaddr;
            if field(tex0, 37) != a {
                tex0 = set_field(tex0, 37, a);
            }
        }
        self.tex[t].tex0 = tex0;
        Ok(new.wrapping_add(self.tex[t].gs_words))
    }

    /// `CTexture::MIPUpdateTextureSelects(old, new)`: each MIPTBP field at the old address moved.
    fn mip_update(&mut self, t: TexId, old: u32, new: u32) {
        let tx = &mut self.tex[t];
        for m in [&mut tx.mip1, &mut tx.mip2].into_iter().flatten() {
            for at in MIP_TBP {
                if field(*m, at) == old {
                    *m = set_field(*m, at, new);
                }
            }
        }
    }

    /// One command (op 16's).
    pub fn run(&mut self, c: Cmd) -> Result<Option<Chain>, Refused> {
        Ok(match c {
            Cmd::Load(b) => self.load(b).cloned(),
            Cmd::Signal(b) => {
                self.update_selects(b)?;
                None
            }
            Cmd::Hookup(b) => {
                let l = self.buffers[b].lib;
                self.hookup(b, l)?;
                None
            }
            Cmd::Relocate(b) => {
                self.relocate_all(b);
                None
            }
        })
    }

    /// The bytes a ref reads: a texture's pixels or a palette's CLUT.
    pub fn data<'a>(&self, assets: &'a Assets, d: Data) -> Option<&'a [u8]> {
        match d {
            Data::Texture(t) => {
                let (l, i) = self.tex[t].lib?;
                Some(&assets.libs.get(l)?.texdata.get(i)?.pixels)
            }
            Data::Palette(p) => {
                let (l, i) = self.pal[p].lib;
                Some(&assets.libs.get(l)?.paldata.get(i)?.as_ref()?.clut)
            }
        }
    }

    /// The GIF quadwords a chain sends to PATH3 (the GIF channel walks it: a cnt's data after it, a
    /// ref's at its address, the end tag's data, then stop; the tags themselves are not sent), ready
    /// for `gs::Gs::gif_feed(3, ..)`. A piece past 0x7FFF quadwords reads from 0x80000 bytes in, 16
    /// more than the first piece sent: its last quadword is the archive's 16 bytes after the
    /// pixels (`Texture::past`). None where a ref reads further, or that is not known.
    pub fn gif(&self, chain: &Chain, assets: &Assets) -> Option<Vec<[u32; 4]>> {
        let mut out = vec![];
        let mut i = 0;
        let mut refs = chain.refs.iter();
        while i < chain.raw.len() {
            let w = chain.raw[i];
            let (id, qwc) = (w[0] >> 28 & 7, (w[0] & 0xFFFF) as usize);
            match id {
                1 | 7 => {
                    out.extend_from_slice(chain.raw.get(i + 1..i + 1 + qwc)?);
                    i += 1 + qwc;
                    if id == 7 {
                        break;
                    }
                }
                3 => {
                    let r = refs.next()?;
                    let d = self.data(assets, r.data)?;
                    let at = r.offset as usize;
                    let end = at + 16 * qwc;
                    let owned;
                    let bytes = match d.get(at..end) {
                        Some(b) => b,
                        None => {
                            // up to 16 bytes past a texture's pixels: the archive's bytes after
                            // them as the loader left them (gamez's `Texture::past`)
                            let Data::Texture(t) = r.data else { return None };
                            let (l, i) = self.tex[t].lib?;
                            let past = assets.libs.get(l)?.texdata.get(i)?.past?;
                            if end > d.len() + 16 || at > d.len() {
                                return None;
                            }
                            let mut v = d[at..].to_vec();
                            v.extend_from_slice(&past[..end - d.len()]);
                            owned = v;
                            &owned[..]
                        }
                    };
                    for q in bytes.as_chunks::<16>().0 {
                        let mut v = [0u32; 4];
                        for (k, x) in v.iter_mut().enumerate() {
                            *x = u32::from_le_bytes(q[4 * k..4 * k + 4].try_into().unwrap());
                        }
                        out.push(v);
                    }
                    i += 1;
                }
                _ => return None,
            }
        }
        Some(out)
    }

    /// A texture's GIF select (gamez's `Texture::select`, as op 15's packets carry it) with the
    /// registers `SetGifPtrs` points at -- the first TEX0, MIPTBP1, MIPTBP2 of its context --
    /// holding their current (relocated) values. None for the shadow texture (its select is
    /// SetupSpecialTextures', which gamez does not read).
    pub fn select(&self, assets: &Assets, t: TexId) -> Option<Vec<u8>> {
        let tx = &self.tex[t];
        let (l, i) = tx.lib?;
        let src = assets.libs.get(l)?.texdata.get(i)?;
        let mut sel = src.select.clone();
        let c = src.context as u32;
        let count = (u32::from_le_bytes(sel.get(0..4)?.try_into().ok()?) & 0x7FFF) as usize;
        for (reg, v) in [(6 + c, Some(tx.tex0)), (0x34 + c, tx.mip1), (0x36 + c, tx.mip2)] {
            let Some(v) = v else { continue };
            for k in 1..=count {
                let e = 16 * k;
                if e + 16 > sel.len() {
                    break; // the end tag after the select: register 0
                }
                if u32::from_le_bytes(sel[e + 8..e + 12].try_into().unwrap()) == reg {
                    sel[e..e + 8].copy_from_slice(&v.to_le_bytes());
                    break;
                }
            }
        }
        Some(sel)
    }
}

/// `refLoadImage`: an image's load into GS memory -- the registers in a cnt packet, the pixels by
/// reference, in two pieces past 0x7FFF quadwords.
fn load_image(c: &mut Chain, dbp: u32, psm: u32, data: Data, size: u32, w: u32, h: u32) {
    let dbw = if w > 64 { w >> 6 } else { 1 };
    let mut qwc = size >> 4;
    let mut rest = 0;
    if qwc > 0x7FFF {
        rest = qwc - 0x7FFF;
        qwc = 0x7FFF;
    }
    let lohi = |v: u64| [v as u32, (v >> 32) as u32];
    let bitblt = (psm as u64) << 24 | (dbp as u64) << 32 | (dbw as u64) << 48 | (psm as u64) << 56;
    let image = |n: u32| lohi(n as u64 | 1 << 15 | 2u64 << 58);
    let [b0, b1] = lohi(bitblt);
    let [r0, r1] = lohi(w as u64 | (h as u64) << 32);
    let [i0, i1] = image(qwc);
    c.raw.push([0x1000_0006, 0, 0, 0]);
    c.raw.push([4, 0x1000_0000, 0xE, 0]);
    c.raw.push([b0, b1, 0x50, 0]);
    c.raw.push([0, 0, 0x51, 0]);
    c.raw.push([r0, r1, 0x52, 0]);
    c.raw.push([0, 0, 0x53, 0]);
    c.raw.push([i0, i1, 0, 0]);
    c.refs.push(Ref {
        at: c.raw.len(),
        qwc,
        data,
        offset: 0,
    });
    c.raw.push([qwc | 0x3000_0000, 0, 0, 0]);
    if rest != 0 {
        let [i0, i1] = image(rest);
        c.raw.push([0x1000_0001, 0, 0, 0]);
        c.raw.push([i0, i1, 0, 0]);
        c.refs.push(Ref {
            at: c.raw.len(),
            qwc: rest,
            data,
            offset: 0x80000,
        });
        c.raw.push([rest | 0x3000_0000, 0, 0, 0]);
    }
}

// ---- the character texture sets (node_world.cpp) ---------------------------------------------

/// CHARSETCOMMON, CHARSETCUSTOM, CHARSETCUSTOMCHARS (`_RenderPhase`).
const CHARSETCOMMON: i32 = 2;
const CHARSETCUSTOM: i32 = 16;
const CHARSETCUSTOMCHARS: i32 = 17;

impl TexManager {
    /// A texture id (`lib << 16 | index`) as a [`TexId`].
    pub fn tex_id(&self, id: u32) -> Option<TexId> {
        self.texture((id >> 16) as usize, (id & 0xFFFF) as usize)
    }

    /// The texture id (`lib << 16 | index`) of a [`TexId`].
    pub fn id_of(&self, t: TexId) -> Option<u32> {
        let (l, i) = self.tex.get(t)?.lib?;
        Some((l as u32) << 16 | i as u32)
    }

    /// `CDynTexList::Add(tex, true)` into a list of its own: the handle once, its palette after it.
    fn list_add(&self, l: &mut (Vec<TexId>, Vec<PalId>), t: TexId) {
        if l.0.contains(&t) {
            return;
        }
        l.0.push(t);
        if let Some(p) = self.tex[t].palette
            && !l.1.contains(&p)
        {
            l.1.push(p);
        }
    }

    /// `CAssetList::FindMipLevel(phase, t)`: the first texture of a library of the phase (any for
    /// 19) whose mip parents list `t`.
    fn find_mip_level_phase(&self, assets: &Assets, phase: i32, t: TexId) -> Option<TexId> {
        (0..self.tex.len()).find(|&x| {
            self.tex[x]
                .lib
                .is_some_and(|(l, _)| phase == 19 || assets.libs.get(l).is_some_and(|lib| lib.phase == phase))
                && self.tex[x].reverse.contains(&t)
        })
    }

    /// `CWorld::AddTextureAssetCharacter(lib, node)` for the world child `child`: the common set
    /// made first when there is none (CHARSETCOMMON's library, no node, no buffer); unless the
    /// library is the common phase, the node's mesh textures (FindMeshTextures: for CHARSETCUSTOM
    /// -- the SEALs' `clib` -- the first visual's own list when it is a mesh, `mesh`: the clone's
    /// [`gamez::chars::MeshLods::textures`]; else `textures`, [`gamez::chars::Seal::mesh_textures`],
    /// the tree's adds in order) with the textures every character shares
    /// (`m_TextureCharacterCommon`: the light and specular maps LoadWorld added) and their mip
    /// levels of the library's phase (`AddMipLevels`); the node put on every set of the library's
    /// phase whose buffer holds them all (`TexListHolds`), or on a new set with a buffer of its own
    /// named after the node (`doAddBuffer` at TexBufParams[0..2], `SetDynTexList`). Refused: the
    /// custom characters' phase (the decals' list -- runtime state).
    pub fn add_texture_asset_character(
        &mut self,
        assets: &Assets,
        world: &mut gamez::world::World,
        lib: usize,
        child: usize,
        textures: &[u32],
        mesh: Option<&[u32]>,
    ) -> Result<(), Refused> {
        let phase = assets.libs.get(lib).ok_or(Refused("no such library"))?.phase;
        if world.char_sets.is_empty() {
            let common = assets
                .find_lib_phase(CHARSETCOMMON)
                .ok_or(Refused("no CHARSETCOMMON library (FindLib answers null)"))?;
            world.char_sets.push(gamez::world::CharSet {
                lib: common,
                phase: CHARSETCOMMON,
                ..Default::default()
            });
        }
        let node = world.tree.children.get(child).ok_or(Refused("no such world child"))?;
        let landmark = node.flags() & gamez::node::F_LANDMARK != 0;
        let name = String::from_utf8_lossy(&node.name).into_owned();
        // FindMeshTextures: the custom phase finds the first visual's own list when it is a mesh
        // (none otherwise), any other gathers the tree's
        let gathered = if phase == CHARSETCUSTOM { mesh } else { Some(textures) };
        let dyn_list = if phase != CHARSETCOMMON && let Some(textures) = gathered {
            let mut l = (vec![], vec![]);
            for &id in textures {
                let t = self.tex_id(id).ok_or(Refused("a mesh texture not in the manager"))?;
                self.list_add(&mut l, t);
            }
            if !landmark {
                let common: Vec<TexId> = [self.light_map, self.spec_map].into_iter().flatten().chain(self.char_common.iter().copied()).collect();
                for t in common {
                    self.list_add(&mut l, t);
                }
                if phase == CHARSETCUSTOMCHARS {
                    for t in self.decals.clone() {
                        self.list_add(&mut l, t);
                    }
                }
                // AddMipLevels(list, phase)
                let mut i = 0;
                while i < l.0.len() {
                    let mut h = l.0[i];
                    while self.tex[h].mip1.is_some() {
                        match self.find_mip_level_phase(assets, phase, h) {
                            Some(x) => {
                                self.list_add(&mut l, x);
                                h = x;
                            }
                            None => break,
                        }
                    }
                    i += 1;
                }
            }
            Some(l)
        } else {
            None
        };
        if std::env::var_os("TEXMGR_SETS").is_some()
            && let Some(l) = &dyn_list
        {
            let names: Vec<String> = l.0.iter().map(|&t| format!("{}{}", String::from_utf8_lossy(&self.tex[t].name), if self.tex[t].mip1.is_some() { "+m" } else { "" })).collect();
            eprintln!("[tm] set {} phase {phase}: {}", String::from_utf8_lossy(&world.tree.children[child].name), names.join(" "));
        }
        let want: Option<Vec<u32>> = dyn_list
            .as_ref()
            .map(|l| l.0.iter().map(|&t| self.id_of(t).unwrap_or(u32::MAX)).collect());
        let mut added = false;
        for set in world.char_sets.iter_mut() {
            if set.phase != phase {
                continue;
            }
            let holds = match &want {
                None => true,
                Some(w) => {
                    if set.buffer.is_none() {
                        return Err(Refused("TexListHolds on a set with no buffer (null)"));
                    }
                    !set.textures.is_empty() && w.len() <= set.textures.len() && w.iter().all(|t| set.textures.contains(t))
                }
            };
            if holds {
                set.nodes.push(child);
                added = true;
            }
        }
        if !added {
            let (p0, p1) = (self.params[0], self.params[1]);
            let bname = match &dyn_list {
                Some(_) => name,
                None => String::from_utf8_lossy(assets.libs[lib].root_name()).into_owned(),
            };
            let b = self.add_buffer(bname, p0, p1) as usize;
            match &dyn_list {
                Some((t, p)) => self.set_dyn_list(b, t, p),
                None => self.buffer_add_lib(b, lib),
            }
            let textures = self.buffers[b].texs.iter().map(|&t| self.id_of(t).unwrap_or(u32::MAX)).collect();
            world.char_sets.push(gamez::world::CharSet {
                lib,
                phase,
                nodes: vec![child],
                buffer: Some(b),
                textures,
            });
        }
        Ok(())
    }

    /// `CWorld::AddChild`'s common characters, as LoadWorld added them: each world child that is a
    /// common character's (`m_char_common`: made dynamic, `m_socom2_a1` bit 2, bump-mapped) put on
    /// the common set (`AddTextureAssetCharacter(FindLib(CHARSETCOMMON), node)`), in the world's
    /// order. The children taken, by index.
    pub fn add_common_children(&mut self, assets: &Assets, world: &mut gamez::world::World) -> Result<Vec<usize>, Refused> {
        let kids: Vec<usize> = (0..world.tree.children.len())
            .filter(|&i| world.tree.children[i].flags() & gamez::node::F_CHAR_COMMON != 0)
            .collect();
        if kids.is_empty() {
            return Ok(kids);
        }
        let lib = assets.find_lib_phase(CHARSETCOMMON).ok_or(Refused("no CHARSETCOMMON library (FindLib answers null)"))?;
        for &c in &kids {
            self.add_texture_asset_character(assets, world, lib, c, &[], None)?;
        }
        Ok(kids)
    }

    /// `CWorld::AddCustomCharacters` (CMission::Open, after LoadVehicles and CZWeapon::Open):
    /// `FindCustomCharacters` down the world's tree -- a node of type 10 skipped with what is under
    /// it; a bump-mapped node (`m_bumpmap`, bit 11) that is no common character's (`m_socom2_a1` bit
    /// 2) taken and not walked into: a landmark kept for after the walk, any other given the custom
    /// characters' set at once -- then the kept landmarks', each with
    /// `AddTextureAssetCharacter(FindLib(CHARSETCUSTOMCHARS), node)`; its textures gathered as
    /// `FindMeshTextures(node, false, list)` gathers them ([`node_textures`]). The nodes found, by
    /// name. Refused: a found node below a world child (the sets here hold world children).
    pub fn add_custom_characters(&mut self, assets: &Assets, world: &mut gamez::world::World) -> Result<Vec<String>, Refused> {
        use gamez::node::{F_BUMPMAP, F_LANDMARK, Node};
        let lib = assets.find_lib_phase(CHARSETCUSTOMCHARS).ok_or(Refused("no CHARSETCUSTOMCHARS library (FindLib answers null)"))?;
        fn find(n: &Node, path: &mut Vec<usize>, now: &mut Vec<Vec<usize>>, later: &mut Vec<Vec<usize>>) {
            if n.ty() == 10 {
                return;
            }
            if n.flags() & F_BUMPMAP != 0 && !n.character {
                if n.flags() & F_LANDMARK != 0 {
                    later.push(path.clone());
                } else {
                    now.push(path.clone());
                }
                return;
            }
            for (k, c) in n.children.iter().enumerate() {
                path.push(k);
                find(c, path, now, later);
                path.pop();
            }
        }
        let (mut now, mut later) = (vec![], vec![]);
        find(&world.tree, &mut vec![], &mut now, &mut later);
        let mut out = vec![];
        for p in now.into_iter().chain(later) {
            let [child] = p[..] else {
                return Err(Refused("a custom character below a world child (the sets hold world children)"));
            };
            let node = &world.tree.children[child];
            out.push(String::from_utf8_lossy(&node.name).into_owned());
            let tex = node_textures(node, world).ok_or(Refused("FindMeshTextures reads a null handle"))?;
            self.add_texture_asset_character(assets, world, lib, child, &tex, None)?;
        }
        Ok(out)
    }

    /// `CMission::Open`'s `CZWeapon::OpenDecals()` as it reaches the character sets: each decal set of
    /// decals.rdr's `DECAL_SETS` (CMission::Init's `m_decalsRdr`), each entry's `ReadDecalEntry` --
    /// a SETNAME or PERMENANT entry ends there; one with a MATERIALNAME and a TEXTURENAME has its
    /// texture (`CWorld::GetTexHandle`: the asset manager's, by name) put with every character's
    /// (`AddTextureAssetCharacterAll`) for "PERSON", with the decals (`AddTextureAssetDecals`, once)
    /// for any other material. Refused: a texture the libraries do not hold (the null handle).
    pub fn open_decals(&mut self, decals: &gamez::rdr::Value) -> Result<(), Refused> {
        use gamez::rdr;
        let Some(sets) = rdr::findtag(decals, b"DECAL_SETS").and_then(|f| f.value()) else { return Ok(()) };
        for set in sets.items() {
            for e in set.items() {
                if rdr::find_string(e, b"SETNAME").flatten().is_some() || rdr::find_string(e, b"PERMENANT").flatten().is_some() {
                    continue;
                }
                let Some(material) = rdr::find_string(e, b"MATERIALNAME").flatten() else { continue };
                let Some(texture) = rdr::find_string(e, b"TEXTURENAME").flatten() else { continue };
                let t = self.handle(texture).ok_or(Refused("a decal texture the libraries do not hold (GetTexHandle: null)"))?;
                if material == b"PERSON" {
                    self.char_common.push(t);
                } else if !self.decals.contains(&t) {
                    self.decals.push(t);
                }
            }
        }
        Ok(())
    }

    /// `CZWeapon::m_pMarklist->Init()` (CMission::Open, right after OpenDecals) as it reaches the
    /// decals: ReadDecalNames' `ReadBloodDecals`, each `BLOOD_DECALS` entry with a TEXTURENAME its
    /// texture given to `AddTextureAssetDecals` (once). Refused: a texture the libraries do not hold.
    pub fn blood_decals(&mut self, decals: &gamez::rdr::Value) -> Result<(), Refused> {
        use gamez::rdr;
        let Some(list) = rdr::findtag(decals, b"BLOOD_DECALS").and_then(|f| f.value()) else { return Ok(()) };
        for e in list.items() {
            let Some(texture) = rdr::find_string(e, b"TEXTURENAME").flatten() else { continue };
            let t = self.handle(texture).ok_or(Refused("a blood decal texture the libraries do not hold (GetTexHandle: null)"))?;
            if !self.decals.contains(&t) {
                self.decals.push(t);
            }
        }
        Ok(())
    }

    /// `CWorld::RemoveEmptyTextureAssetCharacters` (RenderWorld's start): every set no node is drawn
    /// with taken off the list (its buffer given back: `doDelBuffer`, which moves the later buffers
    /// down -- refused for a set with a buffer, which nothing here deletes yet).
    pub fn remove_empty_char_sets(&mut self, world: &mut gamez::world::World) -> Result<(), Refused> {
        if world.char_sets.iter().any(|s| s.nodes.is_empty() && s.buffer.is_some()) {
            return Err(Refused("an empty character set with a buffer of its own (doDelBuffer): not written"));
        }
        world.char_sets.retain(|s| !s.nodes.is_empty());
        Ok(())
    }
}

/// `FindMeshTextures(node, false, list)` for a node of the world: each visual's own list, then the
/// texture of its material when that is of type 2 (the world's specular map when it has none), down
/// the tree in preorder. Texture ids in the order they are added. `None` where the game reads a
/// null handle.
pub fn node_textures(n: &gamez::node::Node, world: &gamez::world::World) -> Option<Vec<u32>> {
    fn walk(n: &gamez::node::Node, world: &gamez::world::World, out: &mut Vec<u32>) -> Option<()> {
        for v in &n.visuals {
            let v = v.borrow();
            out.extend_from_slice(&v.textures);
            let mat = v.vparams.map_or(0, |p| p[7]);
            if mat != 0 {
                let m = world.materials.get(mat as usize - 1)?;
                if m.ty() == 2 {
                    out.push(match m.tex {
                        Some(t) => t,
                        None => world.spec_map_texture?,
                    });
                }
            }
        }
        for c in &n.children {
            walk(c, world, out)?;
        }
        Some(())
    }
    let mut out = vec![];
    walk(n, world, &mut out)?;
    Some(out)
}
