//! The GS's draws on the GPU: each primitive `gs::Gs` kicks (its resolved state and vertices)
//! rendered with wgpu, offscreen, into GPU buffers that stand for regions of GS local memory -- a
//! colour buffer per FRAME (FBP, FBW, PSM), a depth buffer per ZBUF -- at the frame buffer's own
//! resolution; written back into GS memory when the game reads it (a texture sampling a buffer it
//! drew, a buffer overlapping another, the displayed frame), so the display is read out of memory
//! exactly as frames.c reads it.
//!
//! The pixel pipeline (gs.wgsl) follows gs.c's: colour, fog and Z truncated as gs.c interpolates,
//! textures from the CPU model's decode sampled texel by texel with gs.c's wraps and 8-bit
//! bilinear, the texture function and fog in integers, the alpha test with every AFAIL mode (a
//! second pass for the failing pixels), the Z test, and the blend as dual-source blending so every
//! A/B/D with C = As or FIX is exact up to the GS's truncating >> 7. Approximations, all noted
//! where they are made: Cd is the buffer's float value (the GS reads the stored 8 bits); COLCLAMP
//! is applied when written back (clamp; wrap is not modelled); a 16-bit buffer is quantised only
//! when written back (its dither added to the source term); FBMSK is per channel; DATE is not
//! modelled; C = Ad only in the forms with a DstAlpha factor; buffers are 512 lines.

mod prof;
pub use prof::report as prof_report;

type HashMap<K, V> = gs::fx::FxMap<K, V>;
use std::sync::Arc;

use gs::gs::{DrawCtx, Kind, Vtx};
use gs::mem::{LocalMem, psm};
use gs::tex::{Clut, TexCtx, Texture};

/// Lines a buffer holds (a PS2 frame is 448; a scissor past it is cut here).
pub const ROWS: u32 = 512;
const UNIFORM_STRIDE: u64 = 256;

/// Fault injection for the negative controls (tests only): 1 inverts the blend's destination
/// coefficient's sign.
pub static PLANT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    pos: [f32; 2],
    z: f32,
    fog: f32,
    color: [f32; 4],
    uvq: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct CtxUniform {
    size: [f32; 2],
    zmax: f32,
    pass_mode: u32,
    flags: u32,
    tfx: u32,
    tcc: u32,
    atst: u32,
    aref: u32,
    fog: u32,
    blend: u32,
    fix: u32,
    tw: u32,
    th: u32,
    wms: u32,
    wmt: u32,
    minu: u32,
    maxu: u32,
    minv: u32,
    maxv: u32,
    dimx: [[i32; 4]; 4],
    _pad: [u32; 28],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BlendKey {
    /// Cv = src + dst * src1.a
    Dual,
    /// C = Ad: src and dst factors 0 Zero, 1 One, 2 DstAlpha, 3 OneMinusDstAlpha
    DstAlpha(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipeKey {
    blend: BlendKey,
    write: u32,
    depth_cmp: u8,
    depth_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BufKind {
    Color,
    Depth,
}

/// A region of GS memory held on the GPU.
struct Buf {
    kind: BufKind,
    bp: u32,
    bw: u32,
    psm: u32,
    w: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    /// GPU draws since the last write-back
    dirty: bool,
    /// the bounding box drawn (x0, y0, x1, y1 inclusive), since made
    rect: Option<[i32; 4]>,
    /// its blocks, with the generation each had when it last agreed with memory
    blocks: Vec<(u32, u32)>,
    area: Vec<bool>,
    /// the blocks under `rect`, and a version moved whenever it grows
    drawn: Vec<u32>,
    version: u64,
    /// lines its area covers
    rows: u32,
    /// (lane vujit3) kicks drawn into it (any write), and the other buffers' counts when their draws were last
    /// copied in here on the GPU (`alias_copy`)
    draws: u64,
    alias_seen: Vec<(usize, u64)>,
    /// (lane vujit3) the other buffers over its memory with draws not in it, as of `GpuGs::epoch`
    ov: (u64, Vec<usize>),
    /// (lane gpuperf) per pixel its memory address as pa32 (words) / pa16 (halfwords) give it, made at the first GPU
    /// write-back or merge (wb.wgsl's `amap`)
    amap: Option<wgpu::TextureView>,
    /// (lane r1) for a buffer a GPU decode reads (`gpu_texture`'s sources): [`Track`]
    track: Option<Box<Track>>,
}

/// (lane peek) A peek begun ([`GpuGs::peek_ct32_begin`]): the pixels read off memory, and those on the GPU copied
/// into `buf` by submission `sub` (point `gpu[k]` at slot k).
pub struct Peek {
    out: Vec<u32>,
    gpu: Vec<usize>,
    buf: Option<wgpu::Buffer>,
    device: wgpu::Device,
    sub: Option<wgpu::SubmissionIndex>,
}

impl Peek {
    /// The pixels: the copy's submission waited for (alone: later work on the queue is not), its slots stored as
    /// the write-back would store them (`value_of`).
    pub fn finish(self) -> Vec<u32> {
        let mut out = self.out;
        if let (Some(buf), Some(sub)) = (self.buf, self.sub) {
            self.device
                .poll(wgpu::PollType::Wait { submission_index: Some(sub), timeout: None })
                .expect("poll");
            let data = buf.slice(..).get_mapped_range().expect("mapped");
            let f: &[f32] = bytemuck::cast_slice(&data);
            for (s, &n) in self.gpu.iter().enumerate() {
                out[n] = value_of(psm::CT32, &f[s * 64..s * 64 + 4]);
            }
        }
        out
    }
}

/// (lane r1) What a decode source's blocks last received: the draws (a log of sequence numbers and drawn
/// rectangles, a rectangle inside the last one only moving its number; past 64 entries folded into one), the
/// sequence number memory's bytes were last put in each GS block (`upload`), and each block's pixel box.
struct Track {
    log: Vec<(u64, [i32; 4])>,
    merged: Vec<u64>,
    boxes: Vec<[i32; 4]>,
}

impl Track {
    fn drawn(&mut self, seq: u64, r: [i32; 4]) {
        if let Some(l) = self.log.last_mut()
            && l.1[0] <= r[0]
            && l.1[1] <= r[1]
            && l.1[2] >= r[2]
            && l.1[3] >= r[3]
        {
            l.0 = seq;
            return;
        }
        self.log.push((seq, r));
        if self.log.len() > 64 {
            let u = self.log.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |a, (_, r)| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]);
            self.log = vec![(seq, u)];
        }
    }
    /// Whether block `k` holds memory's bytes: put there after every draw whose rectangle meets its pixels.
    fn current(&self, k: usize) -> bool {
        let (m, b) = (self.merged[k], self.boxes[k]);
        self.log.iter().all(|&(s, r)| s < m || r[0] > b[2] || r[2] < b[0] || r[1] > b[3] || r[3] < b[1])
    }
}

/// (lane gpuperf) wb.wgsl's pipelines and their buffers
struct Wb {
    color_layout: wgpu::BindGroupLayout,
    depth_layout: wgpu::BindGroupLayout,
    merge_layout: wgpu::BindGroupLayout,
    color_pipe: wgpu::ComputePipeline,
    depth_pipe: wgpu::ComputePipeline,
    merge_color: wgpu::RenderPipeline,
    merge_depth: wgpu::RenderPipeline,
    wuni: wgpu::Buffer,
    muni: wgpu::Buffer,
    only: wgpu::Buffer,
}

impl Wb {
    fn new(device: &wgpu::Device) -> Wb {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wb.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("wb.wgsl").into()),
        });
        let vis = wgpu::ShaderStages::COMPUTE | wgpu::ShaderStages::FRAGMENT;
        let e = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vis,
            ty,
            count: None,
        };
        let uni = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let utex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let store = |ro| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: ro },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let color_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wb colour"),
            entries: &[
                e(0, uni),
                e(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                e(2, utex),
                e(3, store(false)),
            ],
        });
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wb depth"),
            entries: &[
                e(0, uni),
                e(
                    7,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                e(2, utex),
                e(3, store(false)),
            ],
        });
        let merge_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("merge"),
            entries: &[e(6, uni), e(2, utex), e(4, store(true)), e(5, store(true))],
        });
        let cpipe = |layout: &wgpu::BindGroupLayout, entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(
                    &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: None,
                        bind_group_layouts: &[Some(layout)],
                        immediate_size: 0,
                    }),
                ),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let mlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&merge_layout)],
            immediate_size: 0,
        });
        let rpipe = |depth: bool| {
            let targets = [Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba32Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if depth { "merge depth" } else { "merge colour" }),
                layout: Some(&mlayout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_merge"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(if depth {
                        "fs_merge_depth"
                    } else {
                        "fs_merge_color"
                    }),
                    compilation_options: Default::default(),
                    targets: if depth { &[] } else { &targets },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let buf = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Wb {
            color_pipe: cpipe(&color_layout, "cs_wb_color"),
            depth_pipe: cpipe(&depth_layout, "cs_wb_depth"),
            merge_color: rpipe(false),
            merge_depth: rpipe(true),
            color_layout,
            depth_layout,
            merge_layout,
            wuni: buf("wb params", 32, wgpu::BufferUsages::UNIFORM),
            muni: buf("merge params", 16, wgpu::BufferUsages::UNIFORM),
            only: buf(
                "merge blocks",
                (gs::mem::NBLOCKS / 8) as u64,
                wgpu::BufferUsages::STORAGE,
            ),
        }
    }
}

/// (lane gpuperf) Whether wb.wgsl takes a buffer of this format (its stores are the CPU's `wr_row`/`put` for it).
fn wb_takes(kind: BufKind, p: u32) -> bool {
    match kind {
        BufKind::Color => matches!(p, psm::CT32 | psm::CT24 | psm::CT16 | psm::CT16S),
        BufKind::Depth => matches!(p, psm::Z32 | psm::Z24 | psm::Z16 | psm::Z16S),
    }
}

/// (lane vujit3) A texture over a colour buffer's draws, decoded on the GPU (`gpu_texture`).
struct GpuTex {
    serial: u64,
    group: wgpu::BindGroup,
    clut_buf: wgpu::Buffer,
    params: wgpu::Buffer,
    out_view: wgpu::TextureView,
    /// the decode's bindings (they name the source buffers and the map: `dec_for`)
    dec_group: Option<wgpu::BindGroup>,
    dec_for: (Vec<usize>, usize),
    /// (lane gpuperf) the texel maps on the GPU, each with what it was made for -- the source buffers, (lane gskick)
    /// their places and formats, and rectangles: per texel [1 << 31 | x | y << 12 | shift << 22 | slot << 27, 0]
    /// for a texel out of source `slot`'s pixel, [0, byte address | sub << 24] for one out of memory (vmem). (lane
    /// gskick) Up to four kept, `cur` the one decoded with last: M51's post effect samples one texture from two
    /// source sets in turn (the frames; the frames and its half-size target), which rebuilt a 1024x1024 map, 8 MB,
    /// at each pass (~20 ms)
    maps: Vec<(Vec<(usize, u64, [i32; 4])>, wgpu::Texture)>,
    cur: usize,
    /// what the last decode read: each source's draws, the texture's blocks' generations, the CLUT, and (lane r1)
    /// a hash of the blocks' bytes and whether every source held memory's bytes under the texture
    last: Option<(Vec<(usize, u64)>, Vec<u32>, Vec<u32>, u64, bool)>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct CopyVertex {
    pos: [f32; 2],
    off: [i32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct DecParams {
    tpsm: u32,
    fpsm: u32,
    cpsm: u32,
    ta0: u32,
    ta1: u32,
    aem: u32,
    w: u32,
    h: u32,
}

/// (lane gskick) Whether a draw reads or writes its depth buffer: ZTE with a test other than ALWAYS, or Z written.
/// ZTE on with ZTST ALWAYS and ZMSK set touches nothing there -- M51's post effect draws every pass so, its depth
/// buffer over the half-size colour target it ping-pongs through, which wrote that target back and merged three
/// depth views from memory twice a frame for a buffer the pass never used.
fn z_used(c: &DrawCtx) -> bool {
    c.zte && !(c.ztst == 1 && c.zmsk)
}

/// The texture a draw samples: decoded on the CPU, or on the GPU (its key in `gtex`).
#[derive(Clone)]
enum TexSrc {
    Cpu(Arc<Texture>),
    Gpu(u64),
}

struct Batch {
    color: usize,
    depth: usize,
    uniform: u32,
    tex: Option<u64>,
    pipe: PipeKey,
    first: u32,
    count: u32,
    /// (lane r1) a native draw: its vertex buffer's key and its per-draw quadwords' index; (lane gskick) indexed:
    /// the base vertex (`first`/`count` then index the flush's index buffer)
    native: Option<(u64, u32, Option<i32>)>,
}

struct TexEntry {
    _tex: wgpu::Texture,
    group: wgpu::BindGroup,
}

/// Counters, per renderer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub kicks: u64,
    pub batches: u64,
    pub passes: u64,
    /// buffers written back into memory, and why: a texture read one, another buffer overlapped
    pub writebacks: u64,
    pub tex_from_buffers: u64,
    /// buffers re-read where something other than their own draws wrote memory
    pub merges: u64,
    /// draws whose state this renderer only approximates (DATE; C = Ad outside its forms)
    pub approximated: u64,
    /// (lane vujit3) a depth buffer's draws copied into another over its memory on the GPU (no write-back), and
    /// textures over a buffer's draws decoded on the GPU (no write-back)
    pub alias_copies: u64,
    pub gpu_decodes: u64,
    /// `SOCOM_GPU_VERIFY=1`: those checked against the write-back path
    pub verified: u64,
    /// (lane vujit3) CPU-decoded textures uploaded (each serial once), and their bytes
    pub uploads: u64,
    pub upload_bytes: u64,
    /// (lane gpuperf) `peek_ct32`: answered without a sync, refused (the caller synced), pixels read off the GPU
    pub peeks: u64,
    /// (lane gpuperf) bytes sent to GS memory's GPU copy; write-backs and merges done on the GPU
    pub vmem_bytes: u64,
    pub gpu_writebacks: u64,
    pub gpu_merges: u64,
    pub peek_refused: u64,
    pub peek_gpu_pixels: u64,
}

fn verify() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("SOCOM_GPU_VERIFY").is_some_and(|v| v != "0"))
}

pub struct GpuGs {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
    pub adapter: wgpu::Adapter,
    ctx_layout: wgpu::BindGroupLayout,
    tex_layout: wgpu::BindGroupLayout,
    zinit_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    zinit_pipe: wgpu::RenderPipeline,
    module: wgpu::ShaderModule,
    pipes: HashMap<PipeKey, wgpu::RenderPipeline>,
    bufs: Vec<Buf>,
    textures: HashMap<u64, TexEntry>,
    /// the bytes `textures` holds on the GPU, and the budget (`SOCOM_GPU_TEX_MB`, default 512): past it the cache
    /// is cleared. Every decode gets a new serial, so the cache only grows; a count cap (4,096) let one headless
    /// viewer hold ~7 GB of VRAM and starve the desktop. A cleared entry is uploaded again from the same pixels.
    tex_bytes: u64,
    tex_budget: u64,
    dummy_tex: wgpu::BindGroup,
    verts: Vec<GpuVertex>,
    uniforms: Vec<CtxUniform>,
    batches: Vec<Batch>,
    last_ctx: Option<(u64, u64, usize, usize, u32)>,
    tex_blocks: HashMap<(u32, u32, u32, u32, u32), Vec<u32>>,
    tex_hit: HashMap<((u32, u32, u32, u32, u32), usize), (u64, bool)>,
    /// (lane vujit3) moved whenever a buffer's dirtiness, drawn blocks or area move; per texture the buffers it meets
    epoch: u64,
    /// (lane r1) [`Buf::track`]'s sequence
    track_seq: u64,
    tex_hits: HashMap<(u32, u32, u32, u32, u32), (u64, Vec<usize>)>,
    /// (lane r1) [`Self::texture_memo`]'s last answer: the context, memory's generation, the epoch
    /// (held, so the pointer is never another context's)
    tex_memo: HashMap<usize, (Arc<DrawCtx>, u64, u64, Vec<(usize, u64)>, Option<TexSrc>)>,
    area_version: u64,
    own_serial: u64,
    seen_fb_epoch: u64,
    pub stats: Stats,
    /// (lane vujit3) `SOCOM_GPU_WRITEBACK=1`: every read of a buffer's draws goes through memory (the
    /// write-back and re-read; the checking path the GPU-side copies and decodes are held to)
    eager: bool,
    zcopy_layout: wgpu::BindGroupLayout,
    zcopy_pipe: wgpu::RenderPipeline,
    texdec_layout: wgpu::BindGroupLayout,
    texdec_pipe: wgpu::ComputePipeline,
    gtex: HashMap<TexCtx, GpuTex>,
    gtex_serial: HashMap<u64, TexCtx>,
    /// (lane gpuperf) `SOCOM_GPU_PROF=1`
    prof: Option<prof::Prof>,
    /// (lane gpuperf) GS memory's copy on the GPU (4 MiB, texdec's binding 8): a block is current there when
    /// `vmem_gen` holds `mem.blkgen`'s value for it and `vmem_ok` is set (`vmem_update` before each decode)
    vmem: wgpu::Buffer,
    vmem_gen: Vec<u32>,
    vmem_ok: Vec<bool>,
    /// a 1x1 float texture for texdec's unused source slots
    dummy_float: wgpu::TextureView,
    /// (lane r1) the native draws: their pipelines (layout: ctx, tex, the per-draw quadwords), the batches' vertex
    /// buffers by key (kept for the run, as the sender assumes), this flush's per-draw quadwords
    nlayout: wgpu::PipelineLayout,
    nobj_layout: wgpu::BindGroupLayout,
    /// (lane nmerge) runs of native draws merged into indirect multi-draws (the adapter has the features)
    merge_draws: bool,
    npipes: HashMap<PipeKey, wgpu::RenderPipeline>,
    nvb: HashMap<u64, wgpu::Buffer>,
    nobj: Vec<[u32; 4]>,
    /// (lane r1) this flush's dynamic native vertices (key 0: the clip path's polygons, made each frame)
    ndyn: Vec<u32>,
    /// (lane gskick) the flush's native indices, and the last vertex words put in `ndyn` (where)
    nidx: Vec<u32>,
    ndyn_last: Option<(Arc<Vec<u32>>, u32)>,
    pub native_stats: (u64, u64),
    wb: Wb,
}

impl GpuGs {
    /// A device: the adapter whose name contains `$SOCOM_WGPU_ADAPTER` if set, else the default
    /// high-performance one. Needs dual-source blending and blendable 32-bit float targets.
    pub fn new() -> Result<GpuGs, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        GpuGs::with_instance(&instance, None)
    }

    /// [`GpuGs::new`] on a given instance, the adapter able to present to `surface` if given (a
    /// window's: the viewer presents the displayed frame on this device).
    pub fn with_instance(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<GpuGs, String> {
        let want = std::env::var("SOCOM_WGPU_ADAPTER").ok();
        let adapter = match &want {
            Some(w) => pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()))
                .into_iter()
                .find(|a| a.get_info().name.to_lowercase().contains(&w.to_lowercase()))
                .ok_or(format!("no adapter named like {w}"))?,
            None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                ..Default::default()
            }))
            .map_err(|e| format!("no adapter: {e}"))?,
        };
        let info = adapter.get_info();
        let need = wgpu::Features::DUAL_SOURCE_BLENDING | wgpu::Features::FLOAT32_BLENDABLE;
        if !adapter.features().contains(need) {
            return Err(format!("{} lacks {:?}", info.name, need - adapter.features()));
        }
        // (lane nmerge) indirect draws with a first instance (each merged draw's quadwords): where the adapter has
        // them, runs of native draws go as one multi-draw each
        let merge_draws = adapter.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
            && adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION);
        let need = if merge_draws { need | wgpu::Features::INDIRECT_FIRST_INSTANCE } else { need };
        // (lane gpuperf) SOCOM_GPU_PROF=1: timestamps (prof.rs), when the adapter has them
        let profile = prof::wanted() && adapter.features().contains(prof::FEATURES);
        if prof::wanted() && !profile {
            eprintln!(
                "[gpuperf] {} lacks {:?}: not profiled",
                info.name,
                prof::FEATURES - adapter.features()
            );
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("gs"),
            required_features: if profile { need | prof::FEATURES } else { need },
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: 4096,
                ..wgpu::Limits::default()
            },
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("gs.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gs.wgsl").into()),
        });
        let ctx_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ctx"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(UNIFORM_STRIDE),
                },
                count: None,
            }],
        });
        let utex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tex"),
            entries: &[utex(0)],
        });
        let zinit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("zinit"),
            entries: &[utex(1)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gs"),
            bind_group_layouts: &[Some(&ctx_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let zlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("zinit"),
            bind_group_layouts: &[Some(&zinit_layout)],
            immediate_size: 0,
        });
        let zinit_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zinit"),
            layout: Some(&zlayout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_zinit"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let alias_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alias.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("alias.wgsl").into()),
        });
        let zcopy_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("zcopy"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let zcopy_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zcopy"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("zcopy"),
                bind_group_layouts: &[Some(&zcopy_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &alias_module,
                entry_point: Some("vs_copy"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CopyVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Sint32x2],
                })],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &alias_module,
                entry_point: Some("fs_copy"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let cs_entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let texdec_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texdec"),
            entries: &[
                cs_entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                cs_entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                cs_entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                cs_entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                cs_entry(
                    4,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                // (lane gpuperf) sources 1-3 and GS memory's copy
                cs_entry(
                    5,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                cs_entry(
                    6,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                cs_entry(
                    7,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                cs_entry(
                    8,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let texdec_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("texdec"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("texdec"),
                bind_group_layouts: &[Some(&texdec_layout)],
                immediate_size: 0,
            })),
            module: &alias_module,
            entry_point: Some("cs_texdec"),
            compilation_options: Default::default(),
            cache: None,
        });
        let nobj_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("native obj"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(NATIVE_OBJ_STRIDE),
                },
                count: None,
            }],
        });
        let nlayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gs native"),
            bind_group_layouts: &[Some(&ctx_layout), Some(&tex_layout), Some(&nobj_layout)],
            immediate_size: 0,
        });
        let mut me = GpuGs {
            nlayout,
            nobj_layout,
            merge_draws,
            npipes: HashMap::default(),
            nvb: HashMap::default(),
            nobj: Vec::new(),
            ndyn: Vec::new(),
            nidx: Vec::new(),
            ndyn_last: None,
            native_stats: (0, 0),
            prof: profile.then(|| prof::Prof::new(&device, &queue)),
            vmem: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gs memory"),
                size: gs::mem::MEM_SIZE as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            wb: Wb::new(&device),
            vmem_gen: vec![0; gs::mem::NBLOCKS],
            vmem_ok: vec![false; gs::mem::NBLOCKS],
            dummy_float: device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("dummy float"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default()),
            eager: std::env::var_os("SOCOM_GPU_WRITEBACK").is_some_and(|v| v != "0"),
            zcopy_layout,
            zcopy_pipe,
            texdec_layout,
            texdec_pipe,
            gtex: HashMap::default(),
            gtex_serial: HashMap::default(),
            adapter_name: format!("{} ({:?})", info.name, info.backend),
            adapter: adapter.clone(),
            dummy_tex: {
                let t = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("dummy"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Uint,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &tex_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&t.create_view(&Default::default())),
                    }],
                })
            },
            device,
            queue,
            ctx_layout,
            tex_layout,
            zinit_layout,
            layout,
            zinit_pipe,
            module,
            pipes: HashMap::default(),
            bufs: Vec::new(),
            textures: HashMap::default(),
            tex_bytes: 0,
            tex_budget: std::env::var("SOCOM_GPU_TEX_MB").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(512) << 20,
            verts: Vec::new(),
            uniforms: Vec::new(),
            batches: Vec::new(),
            last_ctx: None,
            tex_blocks: HashMap::default(),
            tex_hit: HashMap::default(),
            epoch: 0,
            tex_hits: HashMap::default(),
            tex_memo: HashMap::default(),
            track_seq: 0,
            area_version: 0,
            own_serial: 1 << 48,
            seen_fb_epoch: 0,
            stats: Stats::default(),
        };
        me.seen_fb_epoch = u64::MAX;
        Ok(me)
    }

    /// (lane r0) The buffers this renderer holds, one line each: kind, bp, bw, psm, rows, draws (a census of the
    /// frame's render targets).
    pub fn census(&self) -> Vec<String> {
        self.bufs
            .iter()
            .map(|b| {
                format!(
                    "{:?} bp {} bw {} psm {:#04x} rows {} draws {}",
                    b.kind, b.bp, b.bw, b.psm, b.rows, b.draws
                )
            })
            .collect()
    }

    /// (lane gpuperf) a timestamp pair's begin, when profiling
    fn ts_begin(&self, enc: &mut wgpu::CommandEncoder, kind: &'static str) -> Option<u32> {
        self.prof.as_ref().and_then(|p| p.begin(enc, kind))
    }
    fn ts_end(&self, enc: &mut wgpu::CommandEncoder, i: Option<u32>) {
        if let Some(p) = &self.prof {
            p.end(enc, i);
        }
    }

    /// (lane gpuperf) `SOCOM_GPU_PROF=1`: the timestamps so far read back (a wait for the GPU) into the totals
    /// `prof_report` prints; a no-op otherwise. Runs by itself after each `sync` and when the set fills.
    pub fn prof_drain(&self) {
        if let Some(p) = &self.prof {
            p.drain(&self.device, &self.queue);
        }
    }

    fn pipeline(&mut self, k: PipeKey) -> &wgpu::RenderPipeline {
        let (device, module, layout) = (&self.device, &self.module, &self.layout);
        self.pipes.entry(k).or_insert_with(|| make_pipe(device, module, layout, k, false))
    }

    /// (lane r1) The native draws' pipeline for a key: `vs_native` over the native vertex layout, the same
    /// fragment stage, blend and depth state as a kick's.
    fn pipeline_native(&mut self, k: PipeKey) -> &wgpu::RenderPipeline {
        let (device, module, layout) = (&self.device, &self.module, &self.nlayout);
        self.npipes.entry(k).or_insert_with(|| make_pipe(device, module, layout, k, true))
    }

    // ---- buffers ------------------------------------------------------------------------------

    /// The buffer for a region (made, and filled from memory, at its first draw), its area at least
    /// `rows` lines: the lines the scissor lets draws reach, not the whole texture -- a frame buffer
    /// is followed in memory by the next buffer, which its texture's spare lines would alias.
    fn buffer(&mut self, mem: &mut LocalMem, kind: BufKind, bp: u32, bw: u32, psm: u32, rows: u32) -> usize {
        let rows = rows.clamp(1, ROWS);
        if let Some(i) = self
            .bufs
            .iter()
            .position(|b| b.kind == kind && b.bp == bp && b.bw == bw && b.psm == psm)
        {
            if self.bufs[i].rows < rows {
                self.set_area(mem, i, rows);
            }
            return i;
        }
        // one already over the same memory goes back into memory first
        let w = (bw.max(1)) * 64;
        let format = if kind == BufKind::Color {
            wgpu::TextureFormat::Rgba32Float
        } else {
            wgpu::TextureFormat::Depth32Float
        };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(if kind == BufKind::Color { "frame" } else { "z" }),
            size: wgpu::Extent3d {
                width: w,
                height: ROWS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            // TEXTURE_BINDING: a presenter samples the displayed colour buffer in place (`drawn_color`)
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let area = vec![false; gs::mem::NBLOCKS];
        let buf = Buf {
            kind,
            bp,
            bw,
            psm,
            w,
            tex,
            view,
            dirty: false,
            rect: None,
            blocks: Vec::new(),
            area,
            drawn: Vec::new(),
            version: 0,
            rows: 0,
            draws: 0,
            alias_seen: Vec::new(),
            ov: (u64::MAX, Vec::new()),
            amap: None,
            track: None,
        };
        self.bufs.push(buf);
        let i = self.bufs.len() - 1;
        self.set_area(mem, i, rows);
        self.upload(mem, i, None);
        i
    }

    fn set_area(&mut self, mem: &mut LocalMem, i: usize, rows: u32) {
        let b = &mut self.bufs[i];
        let mut fresh = Vec::new();
        for y in (0..rows as i32).step_by(8) {
            for x in (0..b.w as i32).step_by(8) {
                let k = LocalMem::block_of(b.psm, b.bp, b.bw, x, y) as usize;
                if !b.area[k] {
                    b.area[k] = true;
                    fresh.push(k as u32);
                }
            }
        }
        b.rows = rows;
        self.area_version += 1;
        self.epoch += 1;
        // other buffers over this memory, with draws not yet in it, go there first
        self.writeback_overlapping(mem, i, false);
        if !fresh.is_empty() && self.bufs[i].rect.is_some() {
            // the new lines take memory's pixels (the buffer has not drawn there)
            self.flush();
            let mut only = vec![false; gs::mem::NBLOCKS];
            for &k in &fresh {
                only[k as usize] = true;
            }
            self.upload(mem, i, Some(&only));
        }
        for &k in &fresh {
            mem.watch_fb(k);
            self.bufs[i].blocks.push((k, mem.blkgen[k as usize]));
        }
    }

    /// A buffer's pixels out of memory: all of them, or those in `only`'s blocks.
    fn upload(&mut self, mem: &LocalMem, i: usize, only: Option<&[bool]>) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        let b = &mut self.bufs[i];
        if let Some(t) = b.track.as_mut() {
            self.track_seq += 1;
            let seq = self.track_seq;
            let area = &b.area;
            for k in 0..t.merged.len() {
                if area[k] && only.is_none_or(|o| o[k]) {
                    t.merged[k] = seq;
                }
            }
        }
        match only {
            // (lane gpuperf) a merge on the GPU, out of memory's copy there
            Some(o) if wb_takes(self.bufs[i].kind, self.bufs[i].psm) => self.gpu_merge(mem, i, o),
            _ => self.upload_(mem, i, only),
        }
        if let Some(t0) = t0 {
            prof::cpu("upload (merge)", t0.elapsed().as_secs_f64());
        }
    }

    /// (lane gpuperf) Buffer `i`'s address map (wb.wgsl's `amap`): per pixel pa32's word or pa16's halfword address.
    fn amap(&mut self, i: usize) -> wgpu::TextureView {
        if let Some(v) = &self.bufs[i].amap {
            return v.clone();
        }
        let b = &self.bufs[i];
        let (w, h) = (b.w, ROWS);
        let (zf, s16) = (
            matches!(b.psm, psm::Z32 | psm::Z24 | psm::Z16 | psm::Z16S),
            matches!(b.psm, psm::CT16S | psm::Z16S),
        );
        let wide = !matches!(b.psm, psm::CT16 | psm::CT16S | psm::Z16 | psm::Z16S);
        let mut data = Vec::with_capacity((w * h) as usize);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                data.push(if wide {
                    gs::mem::pa32(x, y, b.bp, b.bw, zf)
                } else {
                    gs::mem::pa16(x, y, b.bp, b.bw, s16, zf)
                });
            }
        }
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("amap"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            tex.as_image_copy(),
            bytemuck::cast_slice(&data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            size,
        );
        let v = tex.create_view(&Default::default());
        self.bufs[i].amap = Some(v.clone());
        v
    }

    /// (lane gpuperf) `store_rect` on the GPU: wb.wgsl's cs_wb stores the drawn rectangle's pixels into memory's copy
    /// (the blocks under it made current there first), the blocks are read back whole into `mem`, and each block is
    /// touched once per pixel stored in it -- the generations, epochs and drawn marks `wr_row`/`wr` leave.
    /// `SOCOM_GPU_VERIFY=1` checks the bytes against `store_rect`'s (panics on a difference).
    fn gpu_store_rect(&mut self, mem: &mut LocalMem, i: usize) {
        let Some([x0, y0, x1, y1]) = self.bufs[i].rect else {
            return;
        };
        let want = verify().then(|| self.verify_mem(mem, i));
        let blocks = self.bufs[i].drawn.clone();
        self.vmem_update(mem, &blocks);
        let amap = self.amap(i);
        let b = &self.bufs[i];
        let par: [u32; 8] = [x0 as u32, y0 as u32, x1 as u32, y1 as u32, b.psm, 0, 0, 0];
        self.queue
            .write_buffer(&self.wb.wuni, 0, bytemuck::cast_slice(&par));
        let depth = b.kind == BufKind::Depth;
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: if depth {
                &self.wb.depth_layout
            } else {
                &self.wb.color_layout
            },
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.wb.wuni.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: if depth { 7 } else { 1 },
                    resource: wgpu::BindingResource::TextureView(&b.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&amap),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.vmem.as_entire_binding(),
                },
            ],
        });
        let (lo, hi) = (
            *blocks.iter().min().unwrap() as u64 * 256,
            (*blocks.iter().max().unwrap() as u64 + 1) * 256,
        );
        let rb = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wb read-back"),
            size: hi - lo,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.ts_begin(&mut enc, "gpu wb");
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(if depth {
                &self.wb.depth_pipe
            } else {
                &self.wb.color_pipe
            });
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(
                ((x1 - x0 + 1) as u32).div_ceil(8),
                ((y1 - y0 + 1) as u32).div_ceil(8),
                1,
            );
        }
        enc.copy_buffer_to_buffer(&self.vmem, lo, &rb, 0, hi - lo);
        self.ts_end(&mut enc, ts);
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.queue.submit([enc.finish()]);
        rb.slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map wb"));
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        if let Some(t0) = t0 {
            prof::cpu("gpu wb wait", t0.elapsed().as_secs_f64());
        }
        {
            let data = rb.slice(..).get_mapped_range().expect("mapped");
            for &k in &blocks {
                let o = k as usize * 256;
                let r = o - lo as usize;
                mem.bytes[o..o + 256].copy_from_slice(&data[r..r + 256]);
            }
        }
        // the touches: one per pixel stored, per block (block rows 8 high; 8 pixels wide for 32-bit formats, 16 for
        // 16-bit ones -- a block's pixels in a row are consecutive)
        let b = &self.bufs[i];
        let bwid = if matches!(b.psm, psm::CT16 | psm::CT16S | psm::Z16 | psm::Z16S) {
            16
        } else {
            8
        };
        let was = mem.drawing;
        mem.drawing = true;
        for y in y0..=y1 {
            let mut x = x0;
            while x <= x1 {
                let end = (x | (bwid - 1)).min(x1);
                mem.touch_n(
                    LocalMem::block_of(b.psm, b.bp, b.bw, x, y),
                    (end - x + 1) as u32,
                );
                x = end + 1;
            }
        }
        mem.drawing = was;
        // memory's copy holds what memory now does under these blocks
        for &k in &blocks {
            self.vmem_ok[k as usize] = true;
            self.vmem_gen[k as usize] = mem.blkgen[k as usize];
        }
        self.stats.gpu_writebacks += 1;
        if let Some(m) = want {
            let bad = blocks.iter().filter(|&&k| {
                let o = k as usize * 256;
                m.bytes[o..o + 256] != mem.bytes[o..o + 256]
            });
            let bad = bad.count();
            self.stats.verified += 1;
            let b = &self.bufs[i];
            eprintln!(
                "[render] verify gpu write-back {:?} bp {} bw {} psm {:#x}: {} blocks, {bad} differ",
                b.kind,
                b.bp,
                b.bw,
                b.psm,
                blocks.len()
            );
            assert_eq!(
                bad, 0,
                "SOCOM_GPU_VERIFY: the GPU write-back differs from store_rect's"
            );
        }
    }

    /// (lane gpuperf) A merge (`upload` of `only`'s blocks) on the GPU: wb.wgsl's fs_merge draws memory's value into
    /// every pixel of those blocks (their memory current in the copy first), the rest kept. `SOCOM_GPU_VERIFY=1`
    /// checks the buffer's pixels against `upload`'s values (panics on a difference).
    fn gpu_merge(&mut self, mem: &LocalMem, i: usize, only: &[bool]) {
        let blocks: Vec<u32> = (0..only.len() as u32)
            .filter(|&k| only[k as usize])
            .collect();
        if blocks.is_empty() {
            return;
        }
        self.vmem_update(mem, &blocks);
        let mut bits = vec![0u32; gs::mem::NBLOCKS / 32];
        for &k in &blocks {
            bits[k as usize >> 5] |= 1 << (k & 31);
        }
        self.queue
            .write_buffer(&self.wb.only, 0, bytemuck::cast_slice(&bits));
        let amap = self.amap(i);
        let b = &self.bufs[i];
        self.queue
            .write_buffer(&self.wb.muni, 0, bytemuck::cast_slice(&[b.psm, 0, 0, 0]));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.wb.merge_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: self.wb.muni.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&amap),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.vmem.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.wb.only.as_entire_binding(),
                },
            ],
        });
        let depth = b.kind == BufKind::Depth;
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.ts_begin(&mut enc, "gpu merge");
        {
            let ops = wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            };
            let color = [Some(wgpu::RenderPassColorAttachment {
                view: &b.view,
                depth_slice: None,
                resolve_target: None,
                ops,
            })];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("merge"),
                color_attachments: if depth { &[] } else { &color },
                depth_stencil_attachment: depth.then(|| wgpu::RenderPassDepthStencilAttachment {
                    view: &b.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if depth {
                &self.wb.merge_depth
            } else {
                &self.wb.merge_color
            });
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.ts_end(&mut enc, ts);
        self.queue.submit([enc.finish()]);
        self.stats.gpu_merges += 1;
        if verify() {
            let b = &self.bufs[i];
            let (w, h) = (b.w, ROWS);
            let mut bad = 0u64;
            if depth {
                let got = self.read_depth(i);
                let b = &self.bufs[i];
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        if only[LocalMem::block_of(b.psm, b.bp, b.bw, x, y) as usize] {
                            let want = mem.rd(b.psm, b.bp, b.bw, x, y);
                            if (got[(y as u32 * w + x as u32) as usize] as f64 * 4294967296.0)
                                .round() as u32
                                != want
                            {
                                bad += 1;
                            }
                        }
                    }
                }
            } else {
                let got = self.read_color(i, 0, h);
                let b = &self.bufs[i];
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        if only[LocalMem::block_of(b.psm, b.bp, b.bw, x, y) as usize] {
                            let o = ((y as u32 * w + x as u32) * 4) as usize;
                            let want = color_of(b.psm, mem.rd(b.psm, b.bp, b.bw, x, y));
                            if got[o..o + 4]
                                .iter()
                                .zip(&want)
                                .any(|(a, b)| a.to_bits() != b.to_bits())
                            {
                                bad += 1;
                            }
                        }
                    }
                }
            }
            self.stats.verified += 1;
            let b = &self.bufs[i];
            eprintln!(
                "[render] verify gpu merge {:?} bp {} bw {} psm {:#x}: {} blocks, {bad} pixels differ",
                b.kind,
                b.bp,
                b.bw,
                b.psm,
                blocks.len()
            );
            assert_eq!(
                bad, 0,
                "SOCOM_GPU_VERIFY: the GPU merge differs from upload's"
            );
        }
    }
    fn upload_(&mut self, mem: &LocalMem, i: usize, only: Option<&[bool]>) {
        let b = &self.bufs[i];
        let (w, h) = (b.w, ROWS);
        let take = |x: i32, y: i32| only.is_none_or(|o| o[LocalMem::block_of(b.psm, b.bp, b.bw, x, y) as usize]);
        if b.kind == BufKind::Color {
            // (lane vujit2) a merge reads back and writes again only the rows its changed blocks touch (the rest the
            // GPU holds already); every block is 8 pixels wide or more, so a row's blocks are met at every 8th pixel
            let (ry0, ry1) = match only {
                None => (0, h as i32 - 1),
                Some(_) => {
                    let rows: Vec<i32> = (0..h as i32).filter(|&y| (0..w as i32).step_by(8).any(|x| take(x, y))).collect();
                    match (rows.first(), rows.last()) {
                        (Some(&a), Some(&z)) => (a, z),
                        _ => return,
                    }
                }
            };
            let n = (ry1 - ry0 + 1) as u32;
            // (lane vujit3) rows whose every pixel memory replaces need no read-back (a transfer over the whole
            // buffer: M51's 256x256 target, under the texture loads every frame)
            let whole = only.is_some() && (ry0..=ry1).all(|y| (0..w as i32).step_by(8).all(|x| take(x, y)));
            let mut data = if only.is_some() && !whole {
                self.read_color(i, ry0 as u32, n)
            } else if whole {
                vec![0f32; (w * n * 4) as usize]
            } else {
                vec![0f32; (w * h * 4) as usize]
            };
            let b = &self.bufs[i];
            for y in ry0..=ry1 {
                for x in 0..w as i32 {
                    if take(x, y) {
                        let o = (((y - ry0) as u32 * w + x as u32) * 4) as usize;
                        data[o..o + 4].copy_from_slice(&color_of(b.psm, mem.rd(b.psm, b.bp, b.bw, x, y)));
                    }
                }
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &b.tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: ry0 as u32, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 16),
                    rows_per_image: Some(n),
                },
                wgpu::Extent3d {
                    width: w,
                    height: n,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let mut data: Vec<u32> = if only.is_some() {
                self.read_depth(i)
                    .iter()
                    .map(|&d| (d as f64 * 4294967296.0).round() as u32)
                    .collect()
            } else {
                vec![0; (w * h) as usize]
            };
            let b = &self.bufs[i];
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    if take(x, y) {
                        data[(y as u32 * w + x as u32) as usize] = mem.rd(b.psm, b.bp, b.bw, x, y);
                    }
                }
            }
            let src = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("z source"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                src.as_image_copy(),
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.zinit_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&src.create_view(&Default::default())),
                }],
            });
            let mut enc = self.device.create_command_encoder(&Default::default());
            let ts = self.ts_begin(&mut enc, "zinit");
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("zinit"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.bufs[i].view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.zinit_pipe);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            self.ts_end(&mut enc, ts);
            self.queue.submit([enc.finish()]);
        }
    }

    /// Rows `y0..y0 + rows` of a texture `w` wide, `bpp` bytes a texel, read back (in order, packed).
    pub fn readback(&self, tex: &wgpu::Texture, aspect: wgpu::TextureAspect, w: u32, bpp: u32, y0: u32, rows: u32) -> Vec<u8> {
        let row = (w * bpp).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (row * rows) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.ts_begin(&mut enc, "readback");
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: y0, z: 0 },
                aspect,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(rows),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: rows,
                depth_or_array_layers: 1,
            },
        );
        self.ts_end(&mut enc, ts);
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map readback"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let t1 = t0.map(|t0| {
            prof::cpu("readback wait", t0.elapsed().as_secs_f64());
            std::time::Instant::now()
        });
        let data = buf.slice(..).get_mapped_range().expect("mapped");
        let mut out = Vec::with_capacity((w * bpp * rows) as usize);
        for y in 0..rows as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + (w * bpp) as usize]);
        }
        if let Some(t1) = t1 {
            prof::cpu("readback copy", t1.elapsed().as_secs_f64());
        }
        out
    }
    /// (lane vujit2) a colour buffer's rows `y0..y0 + rows` only (a write-back's rectangle, a merge's changed rows:
    /// the whole 512 rows of RGBA32F were read back for each)
    fn read_color(&self, i: usize, y0: u32, rows: u32) -> Vec<f32> {
        let b = &self.bufs[i];
        bytemuck::cast_slice(&self.readback(&b.tex, wgpu::TextureAspect::All, b.w, 16, y0, rows)).to_vec()
    }
    fn read_depth(&self, i: usize) -> Vec<f32> {
        let b = &self.bufs[i];
        bytemuck::cast_slice(&self.readback(&b.tex, wgpu::TextureAspect::DepthOnly, b.w, 4, 0, ROWS)).to_vec()
    }

    /// A buffer's draws into memory (its drawn rectangle).
    fn writeback(&mut self, mem: &mut LocalMem, i: usize) {
        self.flush();
        if self.bufs[i].rect.is_none() {
            self.bufs[i].dirty = false;
            self.epoch += 1;
            return;
        }
        self.stats.writebacks += 1;
        if std::env::var_os("GS_DEBUG").is_some() {
            let b = &self.bufs[i];
            eprintln!(
                "[render] write-back {:?} bp {} bw {} psm {:#x} rect {:?}",
                b.kind, b.bp, b.bw, b.psm, b.rect
            );
        }
        // (lane gpuperf) on the GPU where wb.wgsl takes the format
        if wb_takes(self.bufs[i].kind, self.bufs[i].psm) {
            self.gpu_store_rect(mem, i);
        } else {
            self.store_rect(mem, i);
        }
        self.epoch += 1;
        let b = &mut self.bufs[i];
        b.dirty = false;
        for e in b.blocks.iter_mut() {
            e.1 = mem.blkgen[e.0 as usize];
        }
    }

    /// A buffer's drawn rectangle read back and stored into `mem` (the write-back's stores; no state moved).
    fn store_rect(&self, mem: &mut LocalMem, i: usize) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.store_rect_(mem, i);
        if let Some(t0) = t0 {
            prof::cpu(
                if self.bufs[i].kind == BufKind::Color {
                    "store colour"
                } else {
                    "store depth"
                },
                t0.elapsed().as_secs_f64(),
            );
        }
    }
    fn store_rect_(&self, mem: &mut LocalMem, i: usize) {
        let Some([x0, y0, x1, y1]) = self.bufs[i].rect else { return };
        let was = mem.drawing;
        mem.drawing = true;
        if self.bufs[i].kind == BufKind::Color {
            let data = self.read_color(i, y0 as u32, (y1 - y0 + 1) as u32);
            let b = &self.bufs[i];
            let prof = self.prof.is_some();
            let (mut tc, mut tw) = (0.0, 0.0);
            // (lane vujit2) by row runs (`LocalMem::wr_row`: the same stores and touches as `wr` pixel by pixel)
            let mut row = Vec::with_capacity((x1 - x0 + 1) as usize);
            for y in y0..=y1 {
                let t0 = prof.then(std::time::Instant::now);
                row.clear();
                row.extend((x0..=x1).map(|x| {
                    let o = (((y - y0) as u32 * b.w + x as u32) * 4) as usize;
                    value_of(b.psm, &data[o..o + 4])
                }));
                let t1 = prof.then(std::time::Instant::now);
                if !mem.wr_row(b.psm, b.bp, b.bw, x0, y, &row) {
                    for (x, &v) in (x0..=x1).zip(&row) {
                        mem.wr(b.psm, b.bp, b.bw, x, y, v);
                    }
                }
                if let (Some(t0), Some(t1)) = (t0, t1) {
                    tc += (t1 - t0).as_secs_f64();
                    tw += t1.elapsed().as_secs_f64();
                }
            }
            if prof {
                prof::cpu("store colour: value_of", tc);
                prof::cpu("store colour: wr_row", tw);
            }
        } else {
            let data = self.read_depth(i);
            let b = &self.bufs[i];
            let mut row = Vec::with_capacity((x1 - x0 + 1) as usize);
            for y in y0..=y1 {
                row.clear();
                row.extend((x0..=x1).map(|x| (data[(y as u32 * b.w + x as u32) as usize] as f64 * 4294967296.0).round() as u32));
                if !mem.wr_row(b.psm, b.bp, b.bw, x0, y, &row) {
                    for (x, &v) in (x0..=x1).zip(&row) {
                        mem.wr(b.psm, b.bp, b.bw, x, y, v);
                    }
                }
            }
        }
        mem.drawing = was;
    }

    /// (lane vujit3) `SOCOM_GPU_VERIFY=1`: memory as it would stand had buffer `j` been written back now.
    fn verify_mem(&self, mem: &LocalMem, j: usize) -> LocalMem {
        self.verify_mem_all(mem, &[j])
    }
    /// (lane gpuperf) the same with every buffer of `js` written back
    fn verify_mem_all(&self, mem: &LocalMem, js: &[usize]) -> LocalMem {
        let mut m = LocalMem::new();
        m.bytes.copy_from_slice(&mem.bytes);
        for &j in js {
            self.store_rect(&mut m, j);
        }
        m
    }

    /// Before buffer `i` is drawn into or made: any other buffer over its memory with draws not yet
    /// in memory writes them back (`i` then takes them, `merge`). `alias`: `i` is a depth buffer the kick
    /// tests but does not write -- a depth buffer of its format over the same memory hands its draws over on the
    /// GPU instead (`alias_copy`), staying unwritten (lane vujit3).
    fn writeback_overlapping(&mut self, mem: &mut LocalMem, i: usize, alias: bool) {
        // (lane vujit3) the buffers that meet i, kept while no buffer's dirtiness, drawn blocks or area moves (the
        // search was a map lookup per dirty buffer per kick)
        if self.bufs[i].ov.0 != self.epoch {
            let mut hits = Vec::new();
            for j in 0..self.bufs.len() {
                if j != i && self.bufs[j].dirty && self.bufs[j].drawn.iter().any(|&b| self.bufs[i].area[b as usize]) {
                    hits.push(j);
                }
            }
            self.bufs[i].ov = (self.epoch, hits);
        }
        if self.bufs[i].ov.1.is_empty() {
            return;
        }
        let hits = self.bufs[i].ov.1.clone();
        for j in hits {
            if !self.bufs[j].dirty {
                continue;
            }
            let hit = true;
            if hit {
                if alias && self.can_alias(i, j) {
                    let d = self.bufs[j].draws;
                    if !self.bufs[i].alias_seen.contains(&(j, d)) {
                        self.alias_copy(j, i);
                        if verify() {
                            self.verify_alias(mem, j, i);
                        }
                        let seen = &mut self.bufs[i].alias_seen;
                        seen.retain(|&(k, _)| k != j);
                        seen.push((j, d));
                    }
                } else {
                    self.writeback(mem, j);
                }
            }
        }
    }

    /// (lane vujit3) `SOCOM_GPU_VERIFY=1`: depth buffer `i` after `alias_copy(j, i)` against what `j`'s
    /// write-back and `i`'s merge would leave in it, over `i`'s area (panics on a difference).
    fn verify_alias(&mut self, mem: &LocalMem, j: usize, i: usize) {
        let m = self.verify_mem(mem, j);
        let got = self.read_depth(i);
        let b = &self.bufs[i];
        let mut bad = 0;
        for y in 0..b.rows as i32 {
            for x in 0..b.w as i32 {
                let want = m.rd(b.psm, b.bp, b.bw, x, y) as f32 * (1.0 / 4294967296.0);
                if got[(y as u32 * b.w + x as u32) as usize].to_bits() != want.to_bits() {
                    bad += 1;
                }
            }
        }
        self.stats.verified += 1;
        eprintln!("[render] verify alias copy bw {} -> bw {}: {} pixels, {bad} differ", self.bufs[j].bw, b.bw, b.rows * b.w);
        assert_eq!(bad, 0, "SOCOM_GPU_VERIFY: the alias copy differs from the write-back");
    }

    /// (lane vujit3) `SOCOM_GPU_VERIFY=1`: a texture decoded on the GPU against the CPU's decode out of memory
    /// with buffer `j` written back (panics on a difference).
    fn verify_texture(&mut self, mem: &LocalMem, clut: &Clut, t: &TexCtx, js: &[usize]) {
        let m = self.verify_mem_all(mem, js);
        let want = gs::tex::decode(&m, clut, t);
        let (w, h) = (t.width(), t.height());
        // the decoded texture read back (a copy into a readable texture: the output is storage-only)
        let e = &self.gtex[t];
        let tex = e.out_view.texture();
        let got = self.readback(tex, wgpu::TextureAspect::All, w, 4, 0, h);
        let got: &[u32] = bytemuck::cast_slice(&got);
        let bad = want.iter().zip(got).filter(|(a, b)| a != b).count();
        self.stats.verified += 1;
        eprintln!(
            "[render] verify texture tbp {} psm {:#x} {w}x{h} from {} buffers: {bad} texels differ",
            t.tbp,
            t.psm,
            js.len()
        );
        assert_eq!(
            bad, 0,
            "SOCOM_GPU_VERIFY: the GPU decode differs from the write-back's"
        );
    }

    /// (lane vujit3) Whether depth buffer `j`'s draws can go into `i` on the GPU rather than through memory: both
    /// depth in one format (a block is the same pixels at another place), `i` holding no draws of its own (two
    /// buffers over one memory are never both unwritten).
    fn can_alias(&self, i: usize, j: usize) -> bool {
        let (a, b) = (&self.bufs[i], &self.bufs[j]);
        !self.eager && a.kind == BufKind::Depth && b.kind == BufKind::Depth && a.psm == b.psm && !a.dirty
    }

    /// (lane vujit3) Depth buffer `j`'s blocks under its drawn rectangle into buffer `i`'s area, on the GPU:
    /// what `j`'s write-back and `i`'s merge of the blocks it changed give (the stored Z is the drawn value:
    /// alias.wgsl). Pixels of those blocks outside `j`'s rectangle are memory's in both (merged).
    fn alias_copy(&mut self, j: usize, i: usize) {
        self.flush();
        self.stats.alias_copies += 1;
        let (bj, bi) = (&self.bufs[j], &self.bufs[i]);
        let (bwid, bhgt) = if matches!(bj.psm, psm::Z16 | psm::Z16S | psm::CT16 | psm::CT16S) { (16, 8) } else { (8, 8) };
        let Some([x0, y0, x1, y1]) = bj.rect else { return };
        // the blocks of i's area: where each starts
        let mut at: HashMap<u32, (i32, i32)> = HashMap::default();
        for y in (0..bi.rows as i32).step_by(bhgt) {
            for x in (0..bi.w as i32).step_by(bwid) {
                at.entry(LocalMem::block_of(bi.psm, bi.bp, bi.bw, x, y)).or_insert((x, y));
            }
        }
        let (fw, fh) = (bi.w as f32, ROWS as f32);
        let mut verts: Vec<CopyVertex> = Vec::new();
        let mut y = y0 & !(bhgt as i32 - 1);
        while y <= y1 {
            let mut x = x0 & !(bwid as i32 - 1);
            while x <= x1 {
                let k = LocalMem::block_of(bj.psm, bj.bp, bj.bw, x, y);
                if let Some(&(dx, dy)) = at.get(&k) {
                    let off = [x - dx, y - dy];
                    let c = |px: i32, py: i32| CopyVertex {
                        pos: [px as f32 / fw * 2.0 - 1.0, 1.0 - py as f32 / fh * 2.0],
                        off,
                    };
                    let (ax, ay, bx, by) = (dx, dy, dx + bwid as i32, dy + bhgt as i32);
                    verts.extend([c(ax, ay), c(bx, ay), c(ax, by), c(bx, ay), c(bx, by), c(ax, by)]);
                }
                x += bwid as i32;
            }
            y += bhgt as i32;
        }
        if std::env::var_os("GS_DEBUG").is_some() {
            eprintln!(
                "[render] alias copy depth bp {} bw {} -> bw {}: {} blocks",
                bj.bp,
                bj.bw,
                bi.bw,
                verts.len() / 6
            );
        }
        if verts.is_empty() {
            return;
        }
        let vb = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("zcopy vertices"),
            size: (verts.len() * std::mem::size_of::<CopyVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vb, 0, bytemuck::cast_slice(&verts));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.zcopy_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&bj.view),
            }],
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.ts_begin(&mut enc, "zcopy");
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("zcopy"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &bi.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.zcopy_pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.draw(0..verts.len() as u32, 0..1);
        }
        self.ts_end(&mut enc, ts);
        self.queue.submit([enc.finish()]);
    }

    /// Where memory under a buffer changed other than by its own draws (a transfer, another
    /// buffer's write-back), the buffer takes memory's pixels.
    fn merge(&mut self, mem: &LocalMem) {
        if mem.fb_epoch == self.seen_fb_epoch {
            return;
        }
        for i in 0..self.bufs.len() {
            let changed: Vec<u32> = self.bufs[i]
                .blocks
                .iter()
                .filter(|&&(b, g)| mem.blkgen[b as usize] != g)
                .map(|&(b, _)| b)
                .collect();
            if changed.is_empty() {
                continue;
            }
            self.flush();
            self.stats.merges += 1;
            if std::env::var_os("GS_DEBUG").is_some() {
                let b = &self.bufs[i];
                eprintln!(
                    "[render] merge {:?} bp {} bw {} psm {:#x}: {} blocks from memory (dirty {})",
                    b.kind,
                    b.bp,
                    b.bw,
                    b.psm,
                    changed.len(),
                    b.dirty
                );
            }
            let mut only = vec![false; gs::mem::NBLOCKS];
            for b in changed {
                only[b as usize] = true;
            }
            self.upload(mem, i, Some(&only));
            for e in self.bufs[i].blocks.iter_mut() {
                e.1 = mem.blkgen[e.0 as usize];
            }
        }
        self.seen_fb_epoch = mem.fb_epoch;
    }

    /// The colour buffer at `bp` (blocks), `bw`, `psm` when the GPU holds draws memory does not
    /// have yet: its texture (Rgba32Float, `b.w` wide; colour channels in 0-255 as drawn, alpha
    /// 1.0 for 0x80) -- what a presenter shows without a write-back (the display's pixels then go
    /// through the same rounding `sync` would give them: floor(+1e-3), clamped). None: memory is
    /// current, read it there.
    pub fn drawn_color(&mut self, bp: u32, bw: u32, psm: u32) -> Option<(&wgpu::Texture, u32)> {
        self.flush();
        let b = self
            .bufs
            .iter()
            .find(|b| b.kind == BufKind::Color && b.bp == bp && b.bw == bw && b.psm == psm && b.dirty)?;
        Some((&b.tex, b.w))
    }

    /// Everything drawn into memory: what the display, or anything on the CPU, reads next.
    pub fn sync(&mut self, mem: &mut LocalMem) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.sync_(mem);
        if let Some(t0) = t0 {
            prof::cpu("sync (all)", t0.elapsed().as_secs_f64());
            self.prof_drain();
        }
    }
    fn sync_(&mut self, mem: &mut LocalMem) {
        self.flush();
        for i in 0..self.bufs.len() {
            if self.bufs[i].dirty {
                self.writeback(mem, i);
            }
        }
        // (lane vujit4) each write-back marks only its own buffer current (`writeback`): a buffer over another's
        // memory (M51's bw-4 depth view) or one under a transfer not yet merged takes memory's blocks at the next
        // merge, as on the lazy path -- marking every buffer current here left them stale
    }

    /// (lane gpuperf) The CT32 pixels `pts` (GS coordinates, as `LocalMem::rd` takes them) of the buffer at `bp`
    /// (blocks), `bw` as `sync` and then `mem.rd(CT32, ..)` would answer them -- without the sync: no write-back,
    /// no state moved. A pixel inside a dirty colour buffer's drawn rectangle over the same memory (CT32, `bp`,
    /// `bw`) is read off the GPU and stored as the write-back would (`value_of`); any other pixel is memory's.
    /// None (the caller syncs): a case it does not take -- memory changed under a buffer and not merged yet
    /// (`sync` would store the buffer's pixels over it), a sampled block in any other dirty buffer's draws, `bp`
    /// not on a page, or a pixel whose place in the buffer the page arithmetic does not reproduce.
    pub fn peek_ct32(&mut self, mem: &LocalMem, bp: u32, bw: u32, pts: &[(i32, i32)]) -> Option<Vec<u32>> {
        self.peek_ct32_begin(mem, bp, bw, pts).map(Peek::finish)
    }

    /// (lane peek) [`Self::peek_ct32`] without the wait: the GPU pixels' copy recorded and submitted at this point of
    /// the stream (so it reads what a wait here would), their mapping started, and the rest read off memory now;
    /// [`Peek::finish`] waits for that submission alone and gives the pixels. The brightness sample's reader takes it
    /// a frame later, by when the GPU is done: the GS thread no longer waits for the frame to drain (~2.5 ms of
    /// M51 `--play`'s).
    pub fn peek_ct32_begin(&mut self, mem: &LocalMem, bp: u32, bw: u32, pts: &[(i32, i32)]) -> Option<Peek> {
        use gs::mem::pa32;
        self.flush();
        if mem.fb_epoch != self.seen_fb_epoch || bp & 31 != 0 || bw == 0 {
            self.stats.peek_refused += 1;
            return None;
        }
        let mut out = vec![0u32; pts.len()];
        let mut gpu: Vec<(usize, usize, u32, u32)> = Vec::new(); // (point, buffer, x, y)
        for (n, &(x, y)) in pts.iter().enumerate() {
            let a = pa32(x, y, bp, bw, false);
            let k = (a >> 6) & 16383;
            let mut from: Option<(usize, u32, u32)> = None;
            for (j, b) in self.bufs.iter().enumerate() {
                if !b.dirty || b.drawn.binary_search(&k).is_err() {
                    continue;
                }
                if from.is_some()
                    || b.kind != BufKind::Color
                    || b.psm != psm::CT32
                    || b.bp != bp
                    || b.bw != bw
                {
                    self.stats.peek_refused += 1;
                    return None;
                }
                // the pixel of this buffer at word a: its page relative to bp, the place within the page as (x, y)'s
                let page = ((a >> 11).wrapping_sub(bp >> 5)) & ((gs::mem::VM_MASK >> 13) as u32);
                let (bx, by) = (
                    (page % bw) * 64 + (x as u32 & 63),
                    (page / bw) * 32 + (y as u32 & 31),
                );
                if pa32(bx as i32, by as i32, bp, bw, false) != a {
                    self.stats.peek_refused += 1;
                    return None;
                }
                from = Some((j, bx, by));
            }
            match from {
                Some((j, bx, by))
                    if self.bufs[j].rect.is_some_and(|[x0, y0, x1, y1]| {
                        (x0..=x1).contains(&(bx as i32)) && (y0..=y1).contains(&(by as i32))
                    }) =>
                {
                    gpu.push((n, j, bx, by))
                }
                // outside the drawn rectangle the buffer's pixel is memory's (a write-back stores the rectangle only)
                _ => out[n] = mem.rd(psm::CT32, bp, bw, x, y),
            }
        }
        self.stats.peeks += 1;
        if gpu.is_empty() {
            return Some(Peek { out, gpu: vec![], buf: None, device: self.device.clone(), sub: None });
        }
        // every GPU pixel in one copy and one wait: a 256-byte slot each
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("peek"),
            size: gpu.len() as u64 * 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.ts_begin(&mut enc, "peek");
        for (s, &(_, j, x, y)) in gpu.iter().enumerate() {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.bufs[j].tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: s as u64 * 256,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(1),
                    },
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.ts_end(&mut enc, ts);
        let sub = self.queue.submit([enc.finish()]);
        buf.slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map peek"));
        self.stats.peek_gpu_pixels += gpu.len() as u64;
        Some(Peek { out, gpu: gpu.iter().map(|g| g.0).collect(), buf: Some(buf), device: self.device.clone(), sub: Some(sub) })
    }

    // ---- textures -----------------------------------------------------------------------------

    fn texture_group(&mut self, t: &Texture) -> u64 {
        if !self.textures.contains_key(&t.serial) {
            self.stats.uploads += 1;
            self.stats.upload_bytes += t.px.len() as u64 * 4;
            let bytes = t.w as u64 * t.h as u64 * 4;
            if self.textures.len() > 4096 || self.tex_bytes + bytes > self.tex_budget {
                self.textures.clear();
                self.tex_bytes = 0;
            }
            self.tex_bytes += bytes;
            let size = wgpu::Extent3d {
                width: t.w,
                height: t.h,
                depth_or_array_layers: 1,
            };
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("gs texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                tex.as_image_copy(),
                bytemuck::cast_slice(&t.px),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(t.w * 4),
                    rows_per_image: Some(t.h),
                },
                size,
            );
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.tex_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())),
                }],
            });
            self.textures.insert(t.serial, TexEntry { _tex: tex, group });
        }
        t.serial
    }

    /// The texture a draw samples: the CPU model's decode, unless the game drew into its blocks
    /// on the GPU and has not had it back -- then those buffers go into memory and it is decoded
    /// again from there.
    /// (lane r1) [`Self::texture_for`], each context's last answer kept while it cannot have changed: the same
    /// context (the GS's `Arc`, held: the same registers and watched memory, so no TEX0 and no CLUT load), memory's generation and the buffers' epoch
    /// unmoved (so the same buffers met), and each buffer the texture meets drawn no further (its decode reads
    /// their draws: M51's SEAL textures sit under the 256x256 target's dirty blocks). The SEALs' kicks spent
    /// ~3 us each here (the decode's lookups, block generations and CLUT gathered again).
    fn texture_memo(&mut self, mem: &mut LocalMem, clut: &Clut, ctx: &Arc<DrawCtx>) -> Option<TexSrc> {
        let k = Arc::as_ptr(ctx) as usize;
        if let Some((p, g, e, hits, r)) = self.tex_memo.get(&k)
            && Arc::ptr_eq(p, ctx)
            && *g == mem.mem_gen
            && *e == self.epoch
            && hits.iter().all(|&(j, d)| self.bufs[j].draws == d)
        {
            return r.clone();
        }
        let r = self.texture_for(mem, clut, ctx);
        let t = &ctx.tex;
        if let Some((_, h)) = self.tex_hits.get(&(t.tbp, t.tbw, t.psm, t.tw, t.th)).filter(|(e, _)| *e == self.epoch) {
            let hits = h.iter().map(|&j| (j, self.bufs[j].draws)).collect();
            if self.tex_memo.len() >= 256 {
                self.tex_memo.clear();
            }
            self.tex_memo.insert(k, (ctx.clone(), mem.mem_gen, self.epoch, hits, r.clone()));
        }
        r
    }

    fn texture_for(&mut self, mem: &mut LocalMem, clut: &Clut, ctx: &DrawCtx) -> Option<TexSrc> {
        let t = &ctx.tex;
        let key = (t.tbp, t.tbw, t.psm, t.tw, t.th);
        // (lane vujit2) borrowed, not cloned per kick
        // (lane vujit3) the buffers it meets, kept per texture while no buffer's dirtiness or drawn blocks move
        let hit = match self.tex_hits.get(&key) {
            Some((e, h)) if *e == self.epoch => h.clone(),
            _ => {
                let h = self.texture_hits(t);
                self.tex_hits.insert(key, (self.epoch, h.clone()));
                h
            }
        };
        if hit.is_empty() {
            return match &ctx.texture {
                Some(t) => Some(TexSrc::Cpu(t.clone())),
                // (lane r0) the GS left this one to us (`gs::Gs::gpu_fb_textures`: it touches a buffer's blocks):
                // decoded on the GPU out of memory's copy, or on the CPU where texdec does not take it
                None => Some(match self.gpu_texture(mem, clut, t, &[]) {
                    Some(k) => TexSrc::Gpu(k),
                    None => {
                        self.own_serial += 1;
                        TexSrc::Cpu(Arc::new(Texture {
                            w: t.width(),
                            h: t.height(),
                            px: gs::tex::decode(mem, clut, t),
                            serial: self.own_serial,
                        }))
                    }
                }),
            };
        }
        self.texture_from(mem, clut, ctx, hit)
    }

    fn texture_hits(&mut self, t: &TexCtx) -> Vec<usize> {
        let key = (t.tbp, t.tbw, t.psm, t.tw, t.th);
        let blocks = self.tex_blocks.entry(key).or_insert_with(|| gs::tex::blocks(t));
        let mut hit = Vec::new();
        for (j, b) in self.bufs.iter().enumerate() {
            if !b.dirty {
                continue;
            }
            // whether the buffer's drawn blocks meet the texture's, kept per drawn version (the
            // search is the drawn list against the texture's blocks: thousands a kick otherwise)
            let h = match self.tex_hit.get(&(key, j)) {
                Some(&(ver, h)) if ver == b.version => h,
                _ => {
                    let h = b.drawn.iter().any(|&k| blocks.binary_search(&k).is_ok());
                    self.tex_hit.insert((key, j), (b.version, h));
                    h
                }
            };
            if h {
                hit.push(j);
            }
        }
        hit
    }

    fn texture_from(&mut self, mem: &mut LocalMem, clut: &Clut, ctx: &DrawCtx, hit: Vec<usize>) -> Option<TexSrc> {
        let t = &ctx.tex;
        // (lane gpuperf) the colour buffers texdec reads in place (up to four); any other buffer the texture meets
        // goes into memory first, as before, and the texels under it come out of memory's copy
        let (src, rest): (Vec<usize>, Vec<usize>) = hit.iter().partition(|&&j| self.gpu_source(j));
        if !src.is_empty() && src.len() <= 4 {
            for &j in &rest {
                self.writeback(mem, j);
            }
            if let Some(k) = self.gpu_texture(mem, clut, t, &src) {
                return Some(TexSrc::Gpu(k));
            }
        }
        if std::env::var_os("GS_DEBUG").is_some() {
            let d: Vec<String> = hit
                .iter()
                .map(|&j| {
                    let b = &self.bufs[j];
                    format!(
                        "{:?} bp {} bw {} psm {:#x} dirty {} src {}",
                        b.kind,
                        b.bp,
                        b.bw,
                        b.psm,
                        b.dirty,
                        src.contains(&j)
                    )
                })
                .collect();
            eprintln!(
                "[render] texture tbp {} psm {:#x}: not on the GPU; hits {d:?}",
                t.tbp, t.psm
            );
        }
        for j in hit {
            if self.bufs[j].dirty {
                self.writeback(mem, j);
            }
        }
        self.stats.tex_from_buffers += 1;
        if std::env::var_os("GS_DEBUG").is_some() {
            eprintln!(
                "[render] texture tbp {} tbw {} psm {:#x} {}x{} from buffers",
                t.tbp,
                t.tbw,
                t.psm,
                t.width(),
                t.height()
            );
        }
        self.own_serial += 1;
        Some(TexSrc::Cpu(Arc::new(Texture {
            w: t.width(),
            h: t.height(),
            px: gs::tex::decode(mem, clut, t),
            serial: self.own_serial,
        })))
    }

    /// (lane gpuperf) Whether texdec reads buffer `j`'s draws in place: a dirty colour buffer of a format value_of
    /// stores, with a drawn rectangle.
    fn gpu_source(&self, j: usize) -> bool {
        let b = &self.bufs[j];
        !self.eager
            && b.kind == BufKind::Color
            && matches!(b.psm, psm::CT32 | psm::CT16 | psm::CT16S)
            && b.dirty
            && b.rect.is_some()
    }

    /// (lane gpuperf) The blocks `blocks` (sorted) current in GS memory's GPU copy: those whose generation moved since
    /// they were last sent go up, in runs.
    fn vmem_update(&mut self, mem: &LocalMem, blocks: &[u32]) {
        let mut run: Option<(u32, u32)> = None;
        let mut sent = 0u64;
        let mut flush = |r: Option<(u32, u32)>, me: &Self| {
            if let Some((a, z)) = r {
                let (lo, hi) = (a as usize * 256, (z as usize + 1) * 256);
                me.queue
                    .write_buffer(&me.vmem, lo as u64, &mem.bytes[lo..hi]);
                sent += (hi - lo) as u64;
            }
        };
        for &k in blocks {
            let ku = k as usize;
            if self.vmem_ok[ku] && self.vmem_gen[ku] == mem.blkgen[ku] {
                continue;
            }
            self.vmem_ok[ku] = true;
            self.vmem_gen[ku] = mem.blkgen[ku];
            run = match run {
                Some((a, z)) if z + 1 == k => Some((a, k)),
                r => {
                    flush(r, self);
                    Some((k, k))
                }
            };
        }
        flush(run, self);
        self.stats.vmem_bytes += sent;
    }

    /// (lane vujit3; lane gpuperf: several buffers, memory's texels on the GPU) Texture `t`, whose texels meet the
    /// draws of colour buffers `src` (each `gpu_source`, at most four), decoded on the GPU (alias.wgsl's texdec):
    /// each texel inside a source's drawn rectangle out of its pixel as its write-back would store it, the rest out
    /// of GS memory's GPU copy -- what the sources' write-backs and a decode out of memory give, without the
    /// write-backs (the sources stay unwritten). None: not a case it takes (the write-backs then).
    fn gpu_texture(
        &mut self,
        mem: &LocalMem,
        clut: &Clut,
        t: &TexCtx,
        src: &[usize],
    ) -> Option<u64> {
        if src.len() > 4 || !src.iter().all(|&j| self.gpu_source(j)) {
            return None;
        }
        let (w, h) = (t.width(), t.height());
        if !self.gtex.contains_key(t) {
            let size = wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            };
            let mk = |label, format, usage| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let out = mk(
                "gpu texture",
                wgpu::TextureFormat::Rgba8Uint,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            );
            let clut_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu texture clut"),
                size: 768 * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let params = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu texture params"),
                size: std::mem::size_of::<DecParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let out_view = out.create_view(&Default::default());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.tex_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&out_view),
                }],
            });
            self.own_serial += 1;
            let serial = self.own_serial;
            self.gtex_serial.insert(serial, *t);
            self.gtex.insert(
                *t,
                GpuTex {
                    serial,
                    group,
                    clut_buf,
                    params,
                    out_view,
                    dec_group: None,
                    // (sentinels: an empty source list is a real one -- lane r0's memory-only decode)
                    dec_for: (vec![usize::MAX], usize::MAX),
                    maps: vec![],
                    cur: usize::MAX,
                    last: None,
                },
            );
        }
        // the map, made again when a source or its drawn rectangle moves (kept on the GPU between)
        // (lane gskick) keyed by what `texel_map` reads -- each source's place, format and rectangle -- not its drawn
        // version, which moves every time a written-back buffer is drawn again (M51's post effect reads its half-size
        // target in place: the 1024x1024 map, 8 MB, was made again each pass)
        let want: Vec<(usize, u64, [i32; 4])> = src
            .iter()
            .map(|&j| {
                let b = &self.bufs[j];
                (j, (b.bp as u64) | (b.bw as u64) << 20 | (b.psm as u64) << 32, b.rect.unwrap())
            })
            .collect();
        match self.gtex[t].maps.iter().position(|m| m.0 == want) {
            Some(k) => {
                if self.gtex[t].cur != k {
                    let e = self.gtex.get_mut(t).unwrap();
                    e.cur = k;
                    e.last = None;
                }
            }
            None => {
                if self.prof.is_some() {
                    prof::cpu("texdec map made", 0.0);
                }
                let srcs: Vec<&Buf> = src.iter().map(|&j| &self.bufs[j]).collect();
                let map = texel_map(t, &srcs)?;
                let e = self.gtex.get_mut(t).unwrap();
                let k = if e.maps.len() < 4 {
                    let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("gpu texture map"),
                        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rg32Uint,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    e.maps.push((vec![], tex));
                    e.maps.len() - 1
                } else {
                    // the slot after the one in use, round
                    (e.cur.wrapping_add(1)) % e.maps.len()
                };
                self.queue.write_texture(
                    e.maps[k].1.as_image_copy(),
                    bytemuck::cast_slice(&map),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 8),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                e.maps[k].0 = want;
                e.cur = k;
                // (a rewritten slot invalidates the bind group made over it)
                e.dec_for = (vec![usize::MAX], usize::MAX);
                e.last = None;
            }
        }
        if self.gtex[t].dec_for.0 != src || self.gtex[t].dec_for.1 != self.gtex[t].cur {
            let views: Vec<&wgpu::TextureView> = (0..4)
                .map(|k| {
                    src.get(k)
                        .map_or(&self.dummy_float, |&j| &self.bufs[j].view)
                })
                .collect();
            let e = &self.gtex[t];
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.texdec_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: e.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(
                            &e.maps[e.cur].1.create_view(&Default::default()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: e.clut_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&e.out_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(views[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(views[2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(views[3]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: self.vmem.as_entire_binding(),
                    },
                ],
            });
            let e = self.gtex.get_mut(t).unwrap();
            e.dec_group = Some(group);
            e.dec_for = (src.to_vec(), e.cur);
            e.last = None;
        }
        // what this decode reads: the sources' draws, memory under the texture, the CLUT
        let blocks = self
            .tex_blocks
            .entry((t.tbp, t.tbw, t.psm, t.tw, t.th))
            .or_insert_with(|| gs::tex::blocks(t))
            .clone();
        let gens: Vec<u32> = blocks.iter().map(|&k| mem.blkgen[k as usize]).collect();
        let mut cl: Vec<u32> = clut.c32.to_vec();
        cl.extend(clut.c16.iter().map(|&c| c as u32));
        let draws: Vec<(usize, u64)> = src.iter().map(|&j| (j, self.bufs[j].draws)).collect();
        let e = &self.gtex[t];
        if e.last
            .as_ref()
            .is_some_and(|(ld, lg, lc, _, _)| *ld == draws && *lg == gens && *lc == cl)
        {
            return Some(e.serial);
        }
        // (lane r1) the blocks written again with the same bytes (the world buffer's chain is sent every frame): the
        // decode on the GPU stands -- no decode, and no flush before one
        // (lane gskick) only for textures of up to 1,024 blocks (256 KB: the texture-manager loads it is for); the
        // post effect's 1024x1024 CT32 textures (16,384 blocks, 4 MB hashed a decode) change every frame anyway.
        // 0: not hashed, never equal
        let hash = if blocks.len() <= 1024 {
            use std::hash::Hasher;
            let mut h = gs::fx::FxHasher::default();
            for &k in &blocks {
                let o = (k as usize & (gs::mem::NBLOCKS - 1)) * 256;
                h.write(&mem.bytes[o..o + 256]);
            }
            h.finish() | 1
        } else {
            0
        };
        // (lane r1) every source holding memory's bytes under the texture (each of its blocks put there after the
        // last draw that may have touched it: M51's SEAL textures, loaded each frame under the 256x256 target the
        // post effect draws into): the decode reads memory alone, and the draws do not matter
        let mem_cur = src.iter().all(|&j| {
            self.bufs[j].track.as_ref().is_some_and(|t| {
                blocks.iter().all(|&k| {
                    let k = k as usize & (gs::mem::NBLOCKS - 1);
                    !self.bufs[j].area[k] || t.current(k)
                })
            })
        });
        let same = e.last.as_ref().is_some_and(|(ld, _, lc, _, lm)| *lc == cl && (*ld == draws || (*lm && mem_cur)));
        if same
            && let Some((_, _, _, lh, _)) = &e.last
            && *lh == hash
            && hash != 0
        {
            let serial = e.serial;
            self.gtex.get_mut(t).unwrap().last = Some((draws, gens, cl, hash, mem_cur));
            if verify() {
                // (the kept decode held to the write-back's answer, as a new one is)
                self.verify_texture(mem, clut, t, src);
            }
            return Some(serial);
        }
        // a source not tracked yet: from now on (its blocks count as drawn until memory's are put there)
        for &j in src {
            if self.bufs[j].track.is_none() {
                self.track_seq += 1;
                let seq = self.track_seq;
                let b = &self.bufs[j];
                let mut boxes = vec![[i32::MAX, i32::MAX, i32::MIN, i32::MIN]; gs::mem::NBLOCKS];
                let mut y = 0;
                while y < b.rows as i32 {
                    let mut x = 0;
                    while x < b.w as i32 {
                        let k = LocalMem::block_of(b.psm, b.bp, b.bw, x, y) as usize & (gs::mem::NBLOCKS - 1);
                        let bx = &mut boxes[k];
                        *bx = [bx[0].min(x), bx[1].min(y), bx[2].max(x + 7), bx[3].max(y + 7)];
                        x += 8;
                    }
                    y += 8;
                }
                // (everything drawn until memory's bytes are put there)
                let all = [0, 0, b.w as i32 - 1, b.rows as i32 - 1];
                self.bufs[j].track = Some(Box::new(Track { log: vec![(seq, all)], merged: vec![0; gs::mem::NBLOCKS], boxes }));
            }
        }
        let serial = e.serial;
        self.flush();
        self.stats.gpu_decodes += 1;
        self.vmem_update(mem, &blocks);
        let e = &self.gtex[t];
        self.queue.write_buffer(&e.clut_buf, 0, bytemuck::cast_slice(&cl));
        let mut fpsm = 0u32;
        for (k, &j) in src.iter().enumerate() {
            fpsm |= self.bufs[j].psm << (8 * k);
        }
        let params = DecParams {
            tpsm: t.psm,
            fpsm,
            cpsm: t.cpsm,
            ta0: t.ta0,
            ta1: t.ta1,
            aem: t.aem,
            w,
            h,
        };
        self.queue.write_buffer(&e.params, 0, bytemuck::bytes_of(&params));
        let mut enc = self.device.create_command_encoder(&Default::default());
        let ts = self.prof.as_ref().and_then(|p| p.begin(&mut enc, "texdec"));
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.texdec_pipe);
            pass.set_bind_group(0, e.dec_group.as_ref(), &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        if let Some(p) = &self.prof {
            p.end(&mut enc, ts);
        }
        self.queue.submit([enc.finish()]);
        self.gtex.get_mut(t).unwrap().last = Some((draws, gens, cl, hash, mem_cur));
        if verify() {
            self.verify_texture(mem, clut, t, src);
        }
        if std::env::var_os("GS_DEBUG").is_some() {
            let bps: Vec<u32> = src.iter().map(|&j| self.bufs[j].bp).collect();
            eprintln!(
                "[render] texture tbp {} tbw {} psm {:#x} {}x{} decoded on the GPU from bp {:?}",
                t.tbp, t.tbw, t.psm, w, h, bps
            );
        }
        Some(serial)
    }

    // ---- draws ------------------------------------------------------------------------------------

    /// One kicked primitive (the `gs::Gs` kick hook).
    pub fn kick(&mut self, mem: &mut LocalMem, clut: &Clut, kind: Kind, ctx: &Arc<DrawCtx>, v: &[Vtx; 3]) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.kick_(mem, clut, kind, ctx, v);
        if let Some(t0) = t0 {
            prof::cpu("kick", t0.elapsed().as_secs_f64());
        }
    }
    fn kick_(&mut self, mem: &mut LocalMem, clut: &Clut, kind: Kind, ctx: &Arc<DrawCtx>, v: &[Vtx; 3]) {
        self.stats.kicks += 1;
        let c = &**ctx;
        if c.zte && c.ztst == 0 {
            return; // Z test NEVER: nothing drawn, nothing written
        }
        self.merge(mem);
        let rows = (c.scy1 + 1) as u32;
        let ci = self.buffer(mem, BufKind::Color, c.fbp, c.fbw, c.fpsm, rows);
        let zi = self.buffer(mem, BufKind::Depth, c.zbp, c.fbw, c.zpsm, if z_used(c) { rows } else { 1 });
        self.merge(mem);
        self.writeback_overlapping(mem, ci, false);
        if z_used(c) {
            // (lane vujit3) a depth buffer only tested takes another's draws on the GPU
            self.writeback_overlapping(mem, zi, c.zmsk);
        }
        self.merge(mem);
        let tex = if c.tme { self.texture_memo(mem, clut, ctx) } else { None };
        self.merge(mem);
        let tkey = tex.map(|t| match t {
            TexSrc::Cpu(t) => self.texture_group(&t),
            TexSrc::Gpu(k) => k,
        });

        let (passes, two, zwrite) = self.passes_of(c);
        // the vertices
        let first = self.verts.len() as u32;
        self.emit(c, kind, v);
        let count = self.verts.len() as u32 - first;
        if count == 0 {
            return;
        }
        // the drawn rectangle (the primitive's bounds inside the scissor)
        {
            let vs = &self.verts[first as usize..];
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in vs {
                x0 = x0.min(p.pos[0]);
                y0 = y0.min(p.pos[1]);
                x1 = x1.max(p.pos[0]);
                y1 = y1.max(p.pos[1]);
            }
            let w = self.bufs[ci].w as i32;
            let r = [
                (x0.floor() as i32 - 1).max(c.scx0).max(0),
                (y0.floor() as i32 - 1).max(c.scy0).max(0),
                (x1.ceil() as i32).min(c.scx1).min(w - 1),
                (y1.ceil() as i32).min(c.scy1).min(ROWS as i32 - 1),
            ];
            if r[0] > r[2] || r[1] > r[3] {
                self.verts.truncate(first as usize);
                return;
            }
            self.mark_drawn(ci, zi, zwrite, r);
        }
        // one uniform per context and pass mode
        for (mode, pipe) in passes.into_iter().flatten() {
            let ckey = (c.serial, tkey.unwrap_or(0), ci, zi, mode);
            let uniform = if self.last_ctx == Some(ckey) {
                self.uniforms.len() as u32 - 1
            } else {
                // (lane vujit2) a new context (the GS's registers written again) whose uniform is the last one's
                // shares it, so its draws join the last batch: --play's SEALs had made one draw call a triangle
                let u = self.uniform(c, mode, ci);
                if self.uniforms.last().is_none_or(|l| bytemuck::bytes_of(l) != bytemuck::bytes_of(&u)) {
                    self.uniforms.push(u);
                }
                self.last_ctx = Some(ckey);
                self.uniforms.len() as u32 - 1
            };
            self.pipeline(pipe);
            if let Some(b) = self.batches.last_mut()
                && b.color == ci
                && b.depth == zi
                && b.uniform == uniform
                && b.tex == tkey
                && b.pipe == pipe
                && b.first + b.count == first
                && b.native.is_none()
                && !two
            {
                b.count += count;
                continue;
            }
            self.batches.push(Batch {
                color: ci,
                depth: zi,
                uniform,
                tex: tkey,
                pipe,
                first,
                count,
                native: None,
            });
        }
    }

    /// (lane r1) A native draw (`gs::Gs::native`): a geometry batch's triangles drawn by `vs_native` from its cached
    /// vertex buffer (made from `d.verts` the first time its key comes) with the per-draw quadwords `d.obj`, under
    /// the context the batch's kicks would have had -- the buffers, merges, overlapping write-backs, texture and
    /// passes a kick's are. The drawn rectangle is the scissor's (the triangles' bounds are the GPU's).
    pub fn draw_native(&mut self, mem: &mut LocalMem, clut: &Clut, ctx: &Arc<DrawCtx>, d: &gs::gs::NativeDraw) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.draw_native_(mem, clut, ctx, d);
        if let Some(t0) = t0 {
            prof::cpu(if d.key == 0 { "draw_native (clip)" } else { "draw_native" }, t0.elapsed().as_secs_f64());
        }
    }
    fn draw_native_(&mut self, mem: &mut LocalMem, clut: &Clut, ctx: &Arc<DrawCtx>, d: &gs::gs::NativeDraw) {
        self.native_stats.0 += 1;
        // key 0: dynamic (this frame's clipped polygons), into the flush's own buffer; else cached by key
        let dynamic = d.key == 0;
        if !dynamic
            && let Some(v) = &d.verts
            && !self.nvb.contains_key(&d.key)
        {
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("native vertices"),
                size: (v.len() * 4).max(4) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&buf, 0, bytemuck::cast_slice(v));
            self.nvb.insert(d.key, buf);
        }
        if (!dynamic && !self.nvb.contains_key(&d.key)) || (dynamic && d.verts.is_none()) || d.tris == 0 {
            self.native_stats.1 += 1;
            return;
        }
        let c = &**ctx;
        if c.zte && c.ztst == 0 {
            return;
        }
        self.merge(mem);
        let rows = (c.scy1 + 1) as u32;
        let ci = self.buffer(mem, BufKind::Color, c.fbp, c.fbw, c.fpsm, rows);
        let zi = self.buffer(mem, BufKind::Depth, c.zbp, c.fbw, c.zpsm, if z_used(c) { rows } else { 1 });
        self.merge(mem);
        self.writeback_overlapping(mem, ci, false);
        if z_used(c) {
            self.writeback_overlapping(mem, zi, c.zmsk);
        }
        self.merge(mem);
        let tex = if c.tme { self.texture_memo(mem, clut, ctx) } else { None };
        self.merge(mem);
        let tkey = tex.map(|t| match t {
            TexSrc::Cpu(t) => self.texture_group(&t),
            TexSrc::Gpu(k) => k,
        });
        let (passes, _two, zwrite) = self.passes_of(c);
        let w = self.bufs[ci].w as i32;
        let r = [c.scx0.max(0), c.scy0.max(0), c.scx1.min(w - 1), c.scy1.min(ROWS as i32 - 1)];
        if r[0] > r[2] || r[1] > r[3] {
            return;
        }
        self.mark_drawn(ci, zi, zwrite, r);
        // (lane gskick) the vertex words once a flush however many draws share them (a batch's main draw and its
        // passes), and an indexed draw's indices into the flush's index buffer
        let mut base = None;
        let first = if dynamic {
            let v = d.verts.as_ref().unwrap();
            let at = match &self.ndyn_last {
                Some((l, at)) if Arc::ptr_eq(l, v) => *at,
                _ => {
                    let f = (self.ndyn.len() / NATIVE_VERT_WORDS) as u32;
                    self.ndyn.extend(v.iter());
                    self.ndyn_last = Some((v.clone(), f));
                    f
                }
            };
            match &d.idx {
                Some(ix) => {
                    base = Some(at as i32);
                    let f = self.nidx.len() as u32;
                    self.nidx.extend(ix.iter());
                    f
                }
                None => at,
            }
        } else {
            0
        };
        // the per-draw quadwords at their stride
        let oi = (self.nobj.len() as u64 * 16 / NATIVE_OBJ_STRIDE) as u32;
        self.nobj.extend(d.obj.iter().copied());
        self.nobj.resize((oi as usize + 1) * (NATIVE_OBJ_STRIDE as usize / 16), [0; 4]);
        // quadword 50: the context's XYOFFSET (12.4), for the shader's screen place
        self.nobj[oi as usize * (NATIVE_OBJ_STRIDE as usize / 16) + NATIVE_OBJ_QWS] = [c.ofx as u32, c.ofy as u32, 0, 0];
        for (mode, pipe) in passes.into_iter().flatten() {
            let u = self.uniform(c, mode, ci);
            self.uniforms.push(u);
            self.last_ctx = None;
            let uniform = self.uniforms.len() as u32 - 1;
            self.pipeline_native(pipe);
            self.batches.push(Batch {
                color: ci,
                depth: zi,
                uniform,
                tex: tkey,
                pipe,
                first,
                count: 3 * d.tris,
                native: Some((d.key, oi, base)),
            });
        }
    }

    /// (lane r1, out of `kick`) A context's passes (an alpha test whose failing pixels still write something
    /// takes two), whether there are two, and whether Z is written.
    fn passes_of(&mut self, c: &DrawCtx) -> ([Option<(u32, PipeKey)>; 2], bool, bool) {
        // the passes: an alpha test whose failing pixels still write something takes two
        let ate = c.ate && c.atst != 1;
        let two = ate && c.afail != 0;
        let mut write = 0xF;
        for (k, sh) in [(0u32, 0u32), (1, 8), (2, 16), (3, 24)] {
            if (c.fbmsk >> sh) & 0xFF == 0xFF {
                write &= !(1 << k);
            }
        }
        if c.fpsm == psm::CT24 || c.fpsm == psm::Z24 {
            write &= !8; // no alpha stored
        }
        let depth_cmp = if !c.zte {
            1
        } else {
            match c.ztst {
                1 => 1,
                2 => 2,
                _ => 3,
            }
        };
        let zwrite = c.zte && !c.zmsk;
        let blend = if c.abe && c.a_c == 1 {
            let f = |k: i32, d: i32| match (k, d) {
                (0, 0) => Some(0u8),
                (0, 1) => Some(1),
                (1, 0) => Some(2),
                (-1, 1) => Some(3),
                _ => None,
            };
            let ks = (c.a_a == 0) as i32 - (c.a_b == 0) as i32;
            let kd = (c.a_a == 1) as i32 - (c.a_b == 1) as i32;
            match (f(ks, (c.a_d == 0) as i32), f(kd, (c.a_d == 1) as i32)) {
                (Some(s), Some(d)) => BlendKey::DstAlpha(s, d),
                _ => {
                    self.stats.approximated += 1;
                    BlendKey::DstAlpha(1, 0)
                }
            }
        } else {
            BlendKey::Dual
        };
        if c.date {
            self.stats.approximated += 1;
        }
        // (lane vujit3) one or two passes, without an allocation per kick
        let one = PipeKey {
            blend,
            write,
            depth_cmp,
            depth_write: zwrite,
        };
        let passes: [Option<(u32, PipeKey)>; 2] = if !two {
            [Some((0, one)), None]
        } else {
            let (fw, fz) = match c.afail {
                1 => (write, false),
                2 => (0, zwrite),
                _ => (write & 7, false),
            };
            [
                Some((1, one)),
                Some((
                    2,
                    PipeKey {
                        blend,
                        write: fw,
                        depth_cmp,
                        depth_write: fz,
                    },
                )),
            ]
        };

        (passes, two, zwrite)
    }

    /// (lane r1, out of `kick`) Rectangle `r` drawn into colour buffer `ci` and (when Z is written) depth buffer
    /// `zi`: dirty, their drawn rectangles and blocks grown.
    fn mark_drawn(&mut self, ci: usize, zi: usize, zwrite: bool, r: [i32; 4]) {
        for bi in [ci, zi] {
            if bi == zi && !zwrite {
                continue;
            }
            if let Some(t) = self.bufs[bi].track.as_mut() {
                self.track_seq += 1;
                t.drawn(self.track_seq, r);
            }
            let b = &mut self.bufs[bi];
            if !b.dirty {
                self.epoch += 1;
            }
            b.dirty = true;
            b.draws += 1;
            let n = match b.rect {
                None => r,
                Some(o) => [o[0].min(r[0]), o[1].min(r[1]), o[2].max(r[2]), o[3].max(r[3])],
            };
            if b.rect != Some(n) {
                b.rect = Some(n);
                b.version += 1;
                self.epoch += 1;
                let mut seen = std::collections::BTreeSet::new();
                let mut y = n[1] & !7;
                while y <= n[3] {
                    let mut x = n[0] & !7;
                    while x <= n[2] {
                        seen.insert(LocalMem::block_of(b.psm, b.bp, b.bw, x, y));
                        x += 8;
                    }
                    y += 8;
                }
                b.drawn = seen.into_iter().collect();
            }
        }
    }

    fn uniform(&self, c: &DrawCtx, mode: u32, ci: usize) -> CtxUniform {
        let t = &c.tex;
        let fb16 = matches!(c.fpsm, psm::CT16 | psm::CT16S);
        let flags = (c.tme as u32)
            | (c.fge as u32) << 2
            | ((c.ate && c.atst != 1) as u32) << 3
            | (t.linear as u32) << 4
            | (c.abe as u32) << 5
            | (c.pabe as u32) << 6
            | (c.fba as u32) << 7
            | (fb16 as u32) << 8
            | (c.dthe as u32) << 9;
        CtxUniform {
            size: [self.bufs[ci].w as f32, ROWS as f32],
            zmax: c.zmax as f32,
            pass_mode: mode,
            flags,
            tfx: t.tfx,
            tcc: t.tcc,
            atst: c.atst,
            aref: c.aref,
            fog: c.fogr | c.fogg << 8 | c.fogb << 16,
            blend: c.a_a | c.a_b << 2 | c.a_c << 4 | c.a_d << 6,
            fix: c.fix,
            tw: t.tw,
            th: t.th,
            wms: t.wms,
            wmt: t.wmt,
            minu: t.minu,
            maxu: t.maxu,
            minv: t.minv,
            maxv: t.maxv,
            dimx: c.dimx,
            _pad: [0; 28],
        }
    }

    fn emit(&mut self, c: &DrawCtx, kind: Kind, v: &[Vtx; 3]) {
        let px = |v: &Vtx| [(v.x - c.ofx) as f32 / 16.0 + 0.5, (v.y - c.ofy) as f32 / 16.0 + 0.5];
        let uvq = |v: &Vtx| -> [f32; 3] {
            if c.fst {
                [v.u as f32 / 16.0, v.v as f32 / 16.0, 1.0]
            } else {
                [v.s * (1i32 << c.tex.tw) as f32, v.t * (1i32 << c.tex.th) as f32, v.q]
            }
        };
        let col = |v: &Vtx| [v.r as f32, v.g as f32, v.b as f32, v.a as f32];
        match kind {
            Kind::Triangle => {
                for k in v {
                    let color = if c.iip { col(k) } else { col(&v[2]) };
                    self.verts.push(GpuVertex {
                        pos: px(k),
                        z: k.z as f32,
                        fog: k.f as f32,
                        color,
                        uvq: uvq(k),
                    });
                }
            }
            Kind::Sprite => {
                let (a, b) = (&v[0], &v[1]);
                let (pa, pb) = (px(a), px(b));
                let (mut ua, mut ub) = (uvq(a), uvq(b));
                if !c.fst {
                    ua = [ua[0] / ua[2], ua[1] / ua[2], 1.0];
                    ub = [ub[0] / ub[2], ub[1] / ub[2], 1.0];
                }
                let corner = |x: usize, y: usize| GpuVertex {
                    pos: [if x == 0 { pa[0] } else { pb[0] }, if y == 0 { pa[1] } else { pb[1] }],
                    z: b.z as f32,
                    fog: b.f as f32,
                    color: col(b),
                    uvq: [if x == 0 { ua[0] } else { ub[0] }, if y == 0 { ua[1] } else { ub[1] }, 1.0],
                };
                for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 0), (1, 1), (0, 1)] {
                    self.verts.push(corner(x, y));
                }
            }
            Kind::Line | Kind::Point => {
                // gs.c's DDA, a one-pixel quad a step
                let (a, b) = (&v[0], &v[1]);
                let (x0, y0) = ((a.x - c.ofx) as f32 / 16.0, (a.y - c.ofy) as f32 / 16.0);
                let (x1, y1) = ((b.x - c.ofx) as f32 / 16.0, (b.y - c.ofy) as f32 / 16.0);
                let n = if kind == Kind::Point {
                    0
                } else {
                    (x1 - x0).abs().max((y1 - y0).abs()) as i32
                };
                for i in 0..=n {
                    let t = if n != 0 { i as f32 / n as f32 } else { 0.0 };
                    let (x, y) = if kind == Kind::Point {
                        ((a.x - c.ofx) >> 4, (a.y - c.ofy) >> 4)
                    } else {
                        ((x0 + (x1 - x0) * t + 0.5).floor() as i32, (y0 + (y1 - y0) * t + 0.5).floor() as i32)
                    };
                    let lerp = |p: u32, q: u32| (p as f32 + (q as f32 - p as f32) * t).trunc();
                    let color = if kind == Kind::Line && c.iip {
                        [lerp(a.r, b.r), lerp(a.g, b.g), lerp(a.b, b.b), lerp(a.a, b.a)]
                    } else if kind == Kind::Point {
                        col(a)
                    } else {
                        col(b)
                    };
                    let z = if kind == Kind::Point { a.z as f32 } else { lerp(a.z, b.z) };
                    let f = if kind == Kind::Point { a.f } else { b.f } as f32;
                    let uv = if kind == Kind::Point {
                        [a.u as f32 / 16.0, a.v as f32 / 16.0, 1.0]
                    } else {
                        [0.0, 0.0, 1.0]
                    };
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 0), (1, 1), (0, 1)] {
                        self.verts.push(GpuVertex {
                            pos: [(x + dx) as f32, (y + dy) as f32],
                            z,
                            fog: f,
                            color,
                            uvq: uv,
                        });
                    }
                }
            }
        }
    }

    /// Forget every buffer and texture (GS memory is about to be replaced wholesale).
    pub fn reset(&mut self) {
        self.flush();
        self.bufs.clear();
        self.textures.clear();
        self.tex_bytes = 0;
        self.gtex.clear();
        self.gtex_serial.clear();
        self.vmem_ok.iter_mut().for_each(|v| *v = false);
        self.tex_blocks.clear();
        self.tex_hit.clear();
        self.tex_hits.clear();
        self.epoch += 1;
        self.seen_fb_epoch = u64::MAX;
    }

    /// The batched draws out to the GPU.
    pub fn flush(&mut self) {
        let t0 = self.prof.as_ref().map(|_| std::time::Instant::now());
        self.flush_();
        if let Some(t0) = t0 {
            prof::cpu("flush (encode)", t0.elapsed().as_secs_f64());
            if self.prof.as_ref().is_some_and(|p| p.full()) {
                self.prof_drain();
            }
        }
    }
    fn flush_(&mut self) {
        if self.batches.is_empty() {
            self.verts.clear();
            self.uniforms.clear();
            self.nobj.clear();
            self.ndyn.clear();
        self.nidx.clear();
        self.ndyn_last = None;
            self.last_ctx = None;
            return;
        }
        let vb = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vertices"),
            // (lane r1: a flush of native draws alone has no kick vertices; a buffer is bound all the same)
            size: (self.verts.len() * std::mem::size_of::<GpuVertex>()).max(64) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vb, 0, bytemuck::cast_slice(&self.verts));
        if PLANT.load(std::sync::atomic::Ordering::Relaxed) == 1 {
            // negative control: the blend's destination coefficient as the source's
            for u in self.uniforms.iter_mut() {
                let (a, b) = (u.blend & 3, (u.blend >> 2) & 3);
                u.blend = (u.blend & !15) | b | a << 2;
            }
        }
        let ub = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("contexts"),
            size: self.uniforms.len() as u64 * UNIFORM_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&ub, 0, bytemuck::cast_slice(&self.uniforms));
        let ctx_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.ctx_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &ub,
                    offset: 0,
                    size: wgpu::BufferSize::new(UNIFORM_STRIDE),
                }),
            }],
        });
        // (lane r1) the native draws' dynamic vertices
        let ib = (!self.nidx.is_empty()).then(|| {
            let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("native indices"),
                size: (self.nidx.len() * 4) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&b, 0, bytemuck::cast_slice(&self.nidx));
            b
        });
        let dyn_vb = (!self.ndyn.is_empty()).then(|| {
            let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("native dynamic vertices"),
                size: (self.ndyn.len() * 4) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&b, 0, bytemuck::cast_slice(&self.ndyn));
            b
        });
        // (lane r1) the native draws' per-draw quadwords
        let nobj_group = (!self.nobj.is_empty()).then(|| {
            let nb = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("native obj"),
                size: (self.nobj.len() * 16) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&nb, 0, bytemuck::cast_slice(&self.nobj));
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.nobj_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: nb.as_entire_binding(),
                }],
            })
        });
        // (lane nmerge) runs of consecutive native draws that share everything but their quadwords (the same
        // targets, pipeline, texture, context bytes, vertex source and indexed-ness): one indirect multi-draw each,
        // each draw's quadwords by its instance index. `runs[i]` the run starting at batch i: (its length, its
        // first indirect argument's byte offset)
        let mut runs: Vec<Option<(usize, u64)>> = vec![None; self.batches.len()];
        let mut ind: Vec<u32> = vec![];
        if self.merge_draws {
            let same = |a: &Batch, b: &Batch| {
                a.color == b.color
                    && a.depth == b.depth
                    && a.pipe == b.pipe
                    && a.tex == b.tex
                    && matches!((a.native, b.native), (Some((ka, _, ba)), Some((kb, _, bb))) if ka == 0 && kb == 0 && ba.is_some() == bb.is_some())
                    && bytemuck::bytes_of(&self.uniforms[a.uniform as usize]) == bytemuck::bytes_of(&self.uniforms[b.uniform as usize])
            };
            let mut i = 0;
            while i < self.batches.len() {
                let mut j = i + 1;
                while j < self.batches.len() && same(&self.batches[i], &self.batches[j]) {
                    j += 1;
                }
                if j - i > 1 {
                    runs[i] = Some((j - i, (ind.len() * 4) as u64));
                    for b in &self.batches[i..j] {
                        let (_, oi, base) = b.native.unwrap();
                        match base {
                            // DrawIndexedIndirectArgs: index count, instances, first index, base vertex, first instance
                            Some(bv) => ind.extend([b.count, 1, b.first, bv as u32, oi]),
                            // DrawIndirectArgs: vertex count, instances, first vertex, first instance
                            None => ind.extend([b.count, 1, b.first, oi]),
                        }
                    }
                }
                i = j;
            }
        }
        let ind_buf = (!ind.is_empty()).then(|| {
            let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("native indirect"),
                size: (ind.len() * 4) as u64,
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&b, 0, bytemuck::cast_slice(&ind));
            b
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        let mut i = 0;
        while i < self.batches.len() {
            let (ci, zi) = (self.batches[i].color, self.batches[i].depth);
            let (ts, i0) = (self.ts_begin(&mut enc, "draws"), i);
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gs"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.bufs[ci].view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.bufs[zi].view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.stats.passes += 1;
            pass.set_vertex_buffer(0, vb.slice(..));
            while i < self.batches.len() && self.batches[i].color == ci && self.batches[i].depth == zi {
                let b = &self.batches[i];
                if b.native.is_none() {
                    pass.set_pipeline(&self.pipes[&b.pipe]);
                }
                pass.set_bind_group(0, &ctx_group, &[(b.uniform as u64 * UNIFORM_STRIDE) as u32]);
                let tg = b
                    .tex
                    .and_then(|k| {
                        self.textures
                            .get(&k)
                            .map(|e| &e.group)
                            .or_else(|| self.gtex_serial.get(&k).and_then(|t| self.gtex.get(t)).map(|e| &e.group))
                    })
                    .unwrap_or(&self.dummy_tex);
                pass.set_bind_group(1, tg, &[]);
                match b.native {
                    // (lane r1) a native draw: its pipeline, per-draw quadwords and vertex buffer; the kicks' after
                    Some((key, oi, base)) => {
                        pass.set_pipeline(&self.npipes[&b.pipe]);
                        pass.set_bind_group(2, nobj_group.as_ref().unwrap(), &[]);
                        pass.set_vertex_buffer(0, if key == 0 { dyn_vb.as_ref().unwrap().slice(..) } else { self.nvb[&key].slice(..) });
                        if base.is_some() {
                            pass.set_index_buffer(ib.as_ref().unwrap().slice(..), wgpu::IndexFormat::Uint32);
                        }
                        match (runs[i], base) {
                            // (lane nmerge) a run: one call, and the batches after its first skipped
                            (Some((n, at)), Some(_)) => {
                                if self.prof.is_some() {
                                    prof::cpu("merged native draw runs", 0.0);
                                }
                                pass.multi_draw_indexed_indirect(ind_buf.as_ref().unwrap(), at, n as u32);
                                self.stats.batches += n as u64 - 1;
                                i += n - 1;
                            }
                            (Some((n, at)), None) => {
                                pass.multi_draw_indirect(ind_buf.as_ref().unwrap(), at, n as u32);
                                self.stats.batches += n as u64 - 1;
                                i += n - 1;
                            }
                            (None, Some(bv)) => pass.draw_indexed(b.first..b.first + b.count, bv, oi..oi + 1),
                            (None, None) => pass.draw(b.first..b.first + b.count, oi..oi + 1),
                        }
                        pass.set_vertex_buffer(0, vb.slice(..));
                    }
                    None => pass.draw(b.first..b.first + b.count, 0..1),
                }
                self.stats.batches += 1;
                i += 1;
            }
            drop(pass);
            self.ts_end(&mut enc, ts);
            if let Some(p) = &self.prof {
                let nv: u32 = self.batches[i0..i].iter().map(|b| b.count).sum();
                p.pass(ts, self.bufs[ci].w, self.bufs[ci].psm, (i - i0) as u32, nv);
            }
        }
        self.queue.submit([enc.finish()]);
        self.batches.clear();
        self.verts.clear();
        self.uniforms.clear();
        self.nobj.clear();
        self.ndyn.clear();
        self.nidx.clear();
        self.ndyn_last = None;
        self.last_ctx = None;
    }
}

/// A draw pipeline for key `k`: a kick's (`vs_main` over [`GpuVertex`]) or (lane r1) a native draw's (`vs_native`
/// over the native layout: five quadwords of words and the flag word a vertex).
fn make_pipe(device: &wgpu::Device, module: &wgpu::ShaderModule, layout: &wgpu::PipelineLayout, k: PipeKey, native: bool) -> wgpu::RenderPipeline {
    let comp = |sf, df| wgpu::BlendComponent {
        src_factor: sf,
        dst_factor: df,
        operation: wgpu::BlendOperation::Add,
    };
    let f = |n: u8| match n {
        0 => wgpu::BlendFactor::Zero,
        1 => wgpu::BlendFactor::One,
        2 => wgpu::BlendFactor::DstAlpha,
        _ => wgpu::BlendFactor::OneMinusDstAlpha,
    };
    let color = match k.blend {
        BlendKey::Dual => comp(wgpu::BlendFactor::One, wgpu::BlendFactor::Src1Alpha),
        BlendKey::DstAlpha(s, d) => comp(f(s), f(d)),
    };
    let blend = wgpu::BlendState {
        color,
        alpha: comp(wgpu::BlendFactor::One, wgpu::BlendFactor::Zero),
    };
    let cmp = match k.depth_cmp {
        0 => wgpu::CompareFunction::Never,
        1 => wgpu::CompareFunction::Always,
        2 => wgpu::CompareFunction::GreaterEqual,
        _ => wgpu::CompareFunction::Greater,
    };
    let kick_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32x4, 4 => Float32x3];
    let native_attrs = wgpu::vertex_attr_array![0 => Uint32x4, 1 => Uint32x4, 2 => Uint32x4, 3 => Uint32x4, 4 => Uint32x4, 5 => Uint32];
    let vb = if native {
        wgpu::VertexBufferLayout {
            array_stride: (NATIVE_VERT_WORDS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &native_attrs,
        }
    } else {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &kick_attrs,
        }
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if native { "gs native" } else { "gs" }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(if native { "vs_native" } else { "vs_main" }),
            compilation_options: Default::default(),
            buffers: &[Some(vb)],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(k.depth_write),
            depth_compare: Some(cmp),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba32Float,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::from_bits_truncate(k.write),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// (lane r1) A native draw's vertex: client::native::vertex::VERT_WORDS words.
pub const NATIVE_VERT_WORDS: usize = 21;
/// (lane r1) A native draw's per-draw quadwords (client::native::vertex::OBJ_QWS), at this stride in the frame's
/// buffer of them.
pub const NATIVE_OBJ_QWS: usize = 50;
const NATIVE_OBJ_STRIDE: u64 = 1024;

/// A stored pixel as the buffer's floats: colour in 0..255, alpha in units of 0x80.
fn color_of(psm: u32, v: u32) -> [f32; 4] {
    match psm {
        psm::CT16 | psm::CT16S => [
            ((v & 0x1F) << 3) as f32,
            (((v >> 5) & 0x1F) << 3) as f32,
            (((v >> 10) & 0x1F) << 3) as f32,
            if v & 0x8000 != 0 { 1.0 } else { 0.0 },
        ],
        psm::CT24 | psm::Z24 => [(v & 255) as f32, ((v >> 8) & 255) as f32, ((v >> 16) & 255) as f32, 1.0],
        _ => [
            (v & 255) as f32,
            ((v >> 8) & 255) as f32,
            ((v >> 16) & 255) as f32,
            (v >> 24) as f32 / 128.0,
        ],
    }
}

/// The buffer's floats as the stored pixel: the GS's truncation (the blend's >> 7) by flooring,
/// clamped to 8 bits (COLCLAMP), a 16-bit buffer's 5 bits and its alpha bit.
fn value_of(psm: u32, p: &[f32]) -> u32 {
    let q = |f: f32| (f + 1e-3).floor().clamp(0.0, 255.0) as u32;
    let (r, g, b) = (q(p[0]), q(p[1]), q(p[2]));
    let a = ((p[3] * 128.0) + 1e-3).floor().clamp(0.0, 255.0) as u32;
    match psm {
        psm::CT16 | psm::CT16S => (r >> 3) | (g >> 3) << 5 | (b >> 3) << 10 | ((a & 0x80 != 0) as u32) << 15,
        _ => r | g << 8 | b << 16 | a << 24,
    }
}

/// (lane vujit3; lane gpuperf: several sources, memory's texels by address, split texels) Where each texel of `t`
/// lies, as descriptors: 1 << 31 | x | y << 12 | shift << 22 | slot << 27 -- source `slot`'s pixel (x, y) (inside
/// its drawn rectangle) whose stored value (`value_of`) holds the texel's bits from `shift` -- or a | sub << 24,
/// the texel's first byte `a` in memory and the bit `sub` it starts at (alias.wgsl reads it from GS memory's
/// copy). Per texel [d, 0], or [d0 | 1 << 30, d1] for a 32/24-bit texel whose low and high halves lie in two
/// places (16-bit pixels under it). None: a part straddling a source's pixels and memory (not taken).
fn texel_map(t: &TexCtx, srcs: &[&Buf]) -> Option<Vec<[u32; 2]>> {
    use gs::mem::{pa4, pa8, pa16, pa32};
    // every byte of the sources' rectangles: 1 << 31 | (pixel, the byte's shift in the stored value, the slot);
    // a byte two sources hold is refused (two buffers over one memory are never both unwritten)
    let mut at = vec![0u32; gs::mem::MEM_SIZE];
    for (slot, b) in srcs.iter().enumerate() {
        let [x0, y0, x1, y1] = b.rect?;
        let mut put = |a: u32, v: u32| -> Option<()> {
            let e = &mut at[(a & gs::mem::VM_MASK) as usize];
            if *e != 0 {
                return None;
            }
            *e = 1 << 31 | v | (slot as u32) << 27;
            Some(())
        };
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = x as u32 | (y as u32) << 12;
                match b.psm {
                    psm::CT32 => {
                        let a = pa32(x, y, b.bp, b.bw, false) * 4;
                        for k in 0..4 {
                            put(a + k, p | (8 * k) << 22)?;
                        }
                    }
                    _ => {
                        let a = pa16(x, y, b.bp, b.bw, b.psm == psm::CT16S, false) * 2;
                        put(a, p)?;
                        put(a + 1, p | 8 << 22)?;
                    }
                }
            }
        }
    }
    let (w, h) = (t.width() as i32, t.height() as i32);
    let mut out = Vec::with_capacity((w * h) as usize);
    for v in 0..h {
        for u in 0..w {
            // the texel's bytes (consecutive) and the bit it starts at in the first
            let (a, n, sub) = match t.psm {
                psm::CT32 | psm::Z32 => (pa32(u, v, t.tbp, t.tbw, t.psm == psm::Z32) * 4, 4, 0),
                psm::CT24 | psm::Z24 => (pa32(u, v, t.tbp, t.tbw, t.psm == psm::Z24) * 4, 3, 0),
                psm::CT16 | psm::Z16 => (pa16(u, v, t.tbp, t.tbw, false, t.psm == psm::Z16) * 2, 2, 0),
                psm::CT16S | psm::Z16S => (pa16(u, v, t.tbp, t.tbw, true, t.psm == psm::Z16S) * 2, 2, 0),
                psm::T8 => (pa8(u, v, t.tbp, t.tbw), 1, 0),
                psm::T4 => {
                    let n = pa4(u, v, t.tbp, t.tbw);
                    (n >> 1, 1, (n & 1) * 4)
                }
                psm::T8H => (pa32(u, v, t.tbp, t.tbw, false) * 4 + 3, 1, 0),
                psm::T4HL => (pa32(u, v, t.tbp, t.tbw, false) * 4 + 3, 1, 0),
                psm::T4HH => (pa32(u, v, t.tbp, t.tbw, false) * 4 + 3, 1, 4),
                _ => return None,
            };
            let a = a & gs::mem::VM_MASK;
            // the descriptor of bytes lo..lo + cnt: one pixel's (consecutive shifts) or memory's; None when mixed
            let part = |lo: u32, cnt: u32, sub: u32| -> Option<u32> {
                let at_ = |k: u32| at[((a + lo + k) & gs::mem::VM_MASK) as usize];
                let f = at_(0);
                for k in 1..cnt {
                    let e = at_(k);
                    if !((f == 0 && e == 0) || (f != 0 && e == f + ((8 * k) << 22))) {
                        return None;
                    }
                }
                Some(if f == 0 {
                    ((a + lo) & gs::mem::VM_MASK) | sub << 24
                } else {
                    f + (sub << 22)
                })
            };
            match part(0, n, sub) {
                Some(d) => out.push([d, 0]),
                // (lane gpuperf) a 32/24-bit texel over 16-bit pixels: its halves from two places (bit 30)
                None if n >= 3 => out.push([part(0, 2, 0)? | 1 << 30, part(2, n - 2, 0)?]),
                None => return None,
            }
        }
    }
    Some(out)
}
