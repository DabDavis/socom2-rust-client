//! The GS's state and what each register write does (gs.c's G, gs_write, the transfers, the CLUT
//! load, the vertex queue and its kicks), plus the GIF paths in front of it (gif.c).

type HashMap<K, V> = crate::fx::FxMap<K, V>;
use std::sync::Arc;

use crate::mem::{LocalMem, psm};
use crate::regs::{Tex0, addr, bits};
use crate::tex::{Clut, TexCtx, Texture};

/// A vertex as the queue keeps it (gs.c's struct vtx): XY in 12.4 with the offset still in, Z,
/// fog, colour, STQ, UV (14-bit, 10.4 fixed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vtx {
    pub x: i32,
    pub y: i32,
    pub z: u32,
    pub f: u32,
    pub r: u32,
    pub g: u32,
    pub b: u32,
    pub a: u32,
    pub s: f32,
    pub t: f32,
    pub q: f32,
    pub u: u32,
    pub v: u32,
}

/// The primitive kinds a kick draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Point,
    Line,
    Triangle,
    Sprite,
}

/// Everything a primitive is drawn with, read off the registers (gs.c's struct pctx and setup()).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawCtx {
    pub prim: u32,
    pub ctxt: u32,
    pub iip: bool,
    pub tme: bool,
    pub fge: bool,
    pub abe: bool,
    pub fst: bool,
    /// FRAME: base in blocks (FBP x 32), width in 64s, format, write mask
    pub fbp: u32,
    pub fbw: u32,
    pub fpsm: u32,
    pub fbmsk: u32,
    /// ZBUF: base in blocks, format (with 0x30), no-write
    pub zbp: u32,
    pub zpsm: u32,
    pub zmsk: bool,
    /// TEST
    pub ate: bool,
    pub atst: u32,
    pub aref: u32,
    pub afail: u32,
    pub date: bool,
    pub datm: u32,
    pub zte: bool,
    pub ztst: u32,
    /// ALPHA: Cv = ((A - B) * C >> 7) + D; A, B, D: 0 Cs, 1 Cd, 2 zero; C: 0 As, 1 Ad, 2 FIX
    pub a_a: u32,
    pub a_b: u32,
    pub a_c: u32,
    pub a_d: u32,
    pub fix: u32,
    pub pabe: bool,
    pub fba: bool,
    pub colclamp: bool,
    pub dthe: bool,
    pub dimx: [[i32; 4]; 4],
    /// SCISSOR (inclusive), XYOFFSET (12.4)
    pub scx0: i32,
    pub scx1: i32,
    pub scy0: i32,
    pub scy1: i32,
    pub ofx: i32,
    pub ofy: i32,
    pub fogr: u32,
    pub fogg: u32,
    pub fogb: u32,
    pub zmax: u32,
    pub tex: TexCtx,
    /// the decoded texture (tme)
    pub texture: Option<Arc<Texture>>,
    /// a serial for this context (the GPU side batches draws that share one)
    pub serial: u64,
}

/// One kicked primitive.
#[derive(Clone, Debug)]
pub struct Draw {
    pub kind: Kind,
    pub ctx: Arc<DrawCtx>,
    pub v: [Vtx; 3],
}

/// A GIF path's parser (gif.c's struct gpath).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GifPath {
    pub nloop: u32,
    pub nloop0: u32,
    pub nreg: u32,
    pub flg: u32,
    pub eop: u32,
    pub regs: u64,
    pub reg_i: u32,
    pub q: [u32; 4],
    pub nq: u32,
    pub in_tag: bool,
}

/// The host->local transfer's destination (gs.c's T, read at each IMAGE call).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trx {
    pub x: i32,
    pub y: i32,
    pub active: bool,
    pub bits: u32,
    pub nbits: i32,
    pub dbp: u32,
    pub dbw: u32,
    pub dpsm: u32,
    pub dx: i32,
    pub dy: i32,
    pub w: i32,
    pub h: i32,
}

/// The drawing registers (gs.c's G), each as the 64-bit value last written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regs {
    pub prim: u64,
    pub prmode: u64,
    pub prmodecont: u64,
    pub rgbaq: u64,
    pub st: u64,
    pub uv: u64,
    pub fog: u64,
    pub tex0: [u64; 2],
    pub tex1: [u64; 2],
    pub clamp: [u64; 2],
    pub xyoffset: [u64; 2],
    pub scissor: [u64; 2],
    pub alpha: [u64; 2],
    pub test: [u64; 2],
    pub fba: [u64; 2],
    pub frame: [u64; 2],
    pub zbuf: [u64; 2],
    pub texclut: u64,
    pub texa: u64,
    pub fogcol: u64,
    pub dimx: u64,
    pub dthe: u64,
    pub colclamp: u64,
    pub pabe: u64,
    pub bitbltbuf: u64,
    pub trxpos: u64,
    pub trxreg: u64,
    pub trxdir: u64,
    pub cbp0: u64,
    pub cbp1: u64,
}

impl Regs {
    /// In the recorder's order (gsrec.h).
    pub fn to_array(&self) -> [u64; 40] {
        [
            self.prim,
            self.prmode,
            self.prmodecont,
            self.rgbaq,
            self.st,
            self.uv,
            self.fog,
            self.tex0[0],
            self.tex0[1],
            self.tex1[0],
            self.tex1[1],
            self.clamp[0],
            self.clamp[1],
            self.xyoffset[0],
            self.xyoffset[1],
            self.scissor[0],
            self.scissor[1],
            self.alpha[0],
            self.alpha[1],
            self.test[0],
            self.test[1],
            self.fba[0],
            self.fba[1],
            self.frame[0],
            self.frame[1],
            self.zbuf[0],
            self.zbuf[1],
            self.texclut,
            self.texa,
            self.fogcol,
            self.dimx,
            self.dthe,
            self.colclamp,
            self.pabe,
            self.bitbltbuf,
            self.trxpos,
            self.trxreg,
            self.trxdir,
            self.cbp0,
            self.cbp1,
        ]
    }
    pub fn from_array(a: &[u64; 40]) -> Regs {
        Regs {
            prim: a[0],
            prmode: a[1],
            prmodecont: a[2],
            rgbaq: a[3],
            st: a[4],
            uv: a[5],
            fog: a[6],
            tex0: [a[7], a[8]],
            tex1: [a[9], a[10]],
            clamp: [a[11], a[12]],
            xyoffset: [a[13], a[14]],
            scissor: [a[15], a[16]],
            alpha: [a[17], a[18]],
            test: [a[19], a[20]],
            fba: [a[21], a[22]],
            frame: [a[23], a[24]],
            zbuf: [a[25], a[26]],
            texclut: a[27],
            texa: a[28],
            fogcol: a[29],
            dimx: a[30],
            dthe: a[31],
            colclamp: a[32],
            pabe: a[33],
            bitbltbuf: a[34],
            trxpos: a[35],
            trxreg: a[36],
            trxdir: a[37],
            cbp0: a[38],
            cbp1: a[39],
        }
    }
}

/// Counters gs.c keeps (gs_stat_*), per replay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// primitives kicked
    pub kicks: u32,
    /// pixels reaching the pixel pipeline (scissor-rejected ones too: gs.c counts at entry)
    pub pixels: u32,
    /// pixels written to the frame buffer
    pub written: u32,
    /// texture decodes (cache misses)
    pub decodes: u32,
    /// writes by drawing into a block a cached texture had read (gs.c's cache would not see them)
    pub drawn_into_texture: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TexKey {
    tex: TexCtxKey,
    clut: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TexCtxKey {
    tbp: u32,
    tbw: u32,
    psm: u32,
    tw: u32,
    th: u32,
    cpsm: u32,
    ta0: u32,
    ta1: u32,
    aem: u32,
}
struct TexEntry {
    gens: Vec<(u32, u32)>,
    epoch: u32,
    tex: Arc<Texture>,
    /// The source blocks' bytes, hashed: a block rewritten with the same bytes (a buffer's chain
    /// sent again each frame) decodes to the same texture.
    sig: u64,
}

/// The bytes of a texture's blocks (256 each), hashed (FNV-1a over 64-bit words).
fn blocks_sig(mem: &LocalMem, blocks: &[(u32, u32)]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &(b, _) in blocks {
        let at = b as usize * 256;
        if let Some(x) = mem.bytes.get(at..at + 256) {
            for c in x.as_chunks::<8>().0 {
                h = (h ^ u64::from_le_bytes(*c)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    h
}

/// A whole host -> local transfer as [`Gs::image`] last stored it: its destination and pixels,
/// and each block it wrote with the block's generation once it had.
struct XferEntry {
    dest: [u32; 7],
    words: Vec<u32>,
    blocks: Vec<(u32, u32)>,
}

/// Textures to sample instead of the model's own decode, from a kick on (a recording's TEXUSE
/// events with gs.c's decodes): replaying with gs.c's sampler inputs isolates gs.c's texture
/// cache from everything else (before the port's fix of 2026-11-15 it saw transfers only, so a
/// texture the game drew into was sampled stale in recordings made then).
#[derive(Default)]
pub struct SamplerScript {
    pub uses: Vec<(u32, Arc<Texture>)>,
    idx: usize,
    cur: Option<Arc<Texture>>,
    made: Option<(u64, Arc<DrawCtx>)>,
}

impl SamplerScript {
    pub fn new(uses: Vec<(u32, Arc<Texture>)>) -> Self {
        SamplerScript {
            uses,
            ..Default::default()
        }
    }
    fn apply(&mut self, kick: u32, ctx: Arc<DrawCtx>) -> Arc<DrawCtx> {
        while self.idx < self.uses.len() && self.uses[self.idx].0 <= kick {
            self.cur = Some(self.uses[self.idx].1.clone());
            self.made = None;
            self.idx += 1;
        }
        let Some(cur) = &self.cur else { return ctx };
        if !ctx.tme || ctx.texture.as_ref().is_some_and(|t| Arc::ptr_eq(t, cur)) {
            return ctx;
        }
        if let Some((s, c)) = &self.made
            && *s == ctx.serial
        {
            return c.clone();
        }
        let mut c = (*ctx).clone();
        c.texture = Some(cur.clone());
        let c = Arc::new(c);
        self.made = Some((ctx.serial, c.clone()));
        c
    }
}

/// What a kick hook sees: the kick's number in the field, its kind, context and vertices.
/// The hook gets local memory and the CLUT buffer as they stand at the kick (a GPU back end reads
/// textures out of them, and writes back what it drew when the game samples it).
pub type KickHook = Box<dyn FnMut(u32, Kind, &Arc<DrawCtx>, &[Vtx; 3], &mut LocalMem, &Clut)>;

/// (lane r1) A geometry batch drawn by a native renderer instead of VU1's kicks: its cache key (the batch's raw
/// quadwords hashed), its triangle-vertex data the first time the key is sent (`verts`, the renderer's layout),
/// the triangle count, and the per-draw words (`obj`: the header's matrices and the rest, as the renderer reads
/// them). What the GS does with it: [`Gs::native`].
#[derive(Clone, Debug)]
pub struct NativeDraw {
    pub key: u64,
    pub verts: Option<Arc<Vec<u32>>>,
    pub tris: u32,
    pub obj: Arc<Vec<[u32; 4]>>,
    /// (lane gskick) `verts` one record a vertex and these its triangles (three indices each, `tris` of them);
    /// None: `verts` three records a triangle
    pub idx: Option<Arc<Vec<u32>>>,
}
/// (lane r1) What a native draw reaches: the context its triangles draw with, the draw, local memory, the CLUT.
pub type NativeHook = Box<dyn FnMut(&Arc<DrawCtx>, &NativeDraw, &mut LocalMem, &Clut)>;

/// The GS.
pub struct Gs {
    pub mem: LocalMem,
    pub regs: Regs,
    /// the internal Q (ST's, which RGBAQ in PACKED takes)
    pub q: f32,
    pub vq: [Vtx; 3],
    pub nv: usize,
    pub clut: Clut,
    /// (lane vujit3) moved by every CLUT load (and by whoever else writes `clut`); the CLUT hashes kept for it
    pub clut_gen: u64,
    clut_memo: (u64, Vec<(u32, u64)>),
    pub trx: Trx,
    pub paths: [GifPath; 4],
    /// the GS -> host transfer's words (TRXDIR 1)
    pub readback: Vec<u32>,
    /// rasterise in software (gs.c's pixel pipeline, crate::soft), writing local memory
    pub rasterize: bool,
    /// (lane r0) the kick hook decodes, itself, every texture that touches a block a GPU buffer holds
    /// ([`LocalMem::watch_fb`]): the context carries no CPU decode of it (`texture` None with `tme` set). Set
    /// by a GPU back end's owner (the viewer); never with `rasterize`, a sampler script or `draws`.
    pub gpu_fb_textures: bool,
    /// per texture (tbp, tbw, psm, tw, th) whether it touches a GPU-held block, as of `mem.fb_watch_gen`
    fb_touch: crate::fx::FxMap<(u32, u32, u32, u32, u32), (u64, bool)>,
    /// collect every kicked primitive here (for a GPU back end)
    pub draws: Option<Vec<Draw>>,
    /// the tags the parser took, per path (for the recorder's TAG check)
    pub tag_log: Option<Vec<(u32, [u32; 4])>>,
    /// every word fed, per call: (path, words) -- for a check of a stream built elsewhere
    pub feed_log: Option<Vec<(u8, Vec<u32>)>>,
    pub kick_hook: Option<KickHook>,
    /// (lane r1) where [`Gs::native`]'s draws go
    pub native_hook: Option<NativeHook>,
    pub sampler_script: Option<SamplerScript>,
    pub stats: Stats,
    ctx: Option<Arc<DrawCtx>>,
    ctx_epoch: u32,
    /// (lane r1) the contexts made, by what `setup` reads: the registers but the vertex ones (RGBAQ, ST, UV, FOG),
    /// memory's watch epoch (the texture and CLUT blocks) and its frame-buffer watch (`fb_touched`)
    ctx_cache: HashMap<([u64; 40], u32, u64), Arc<DrawCtx>>,
    ctx_serial: u64,
    tex_serial: u64,
    tcache: HashMap<TexKey, TexEntry>,
    /// Host -> local transfers seen whole in one IMAGE ([`Gs::image`]), by the hash of their
    /// destination and pixels.
    xfers: HashMap<u64, XferEntry>,
    /// Whether [`Gs::image`] skips a whole transfer that would change nothing (on by default; off
    /// for the check that the skip changes nothing).
    pub skip_transfers: bool,
    /// Whole transfers skipped (their memory already as they would leave it), and their bytes.
    pub xfers_skipped: u64,
    pub xfers_skipped_bytes: u64,
}

impl Default for Gs {
    fn default() -> Self {
        Self::new()
    }
}

impl Gs {
    pub fn new() -> Gs {
        Gs {
            mem: LocalMem::new(),
            regs: Regs::default(),
            q: 0.0,
            vq: [Vtx::default(); 3],
            nv: 0,
            clut: Clut::default(),
            trx: Trx::default(),
            paths: [GifPath::default(); 4],
            readback: Vec::new(),
            rasterize: false,
            gpu_fb_textures: false,
            fb_touch: Default::default(),
            draws: None,
            tag_log: None,
            feed_log: None,
            kick_hook: None,
            native_hook: None,
            sampler_script: None,
            stats: Stats::default(),
            ctx: None,
            ctx_epoch: 0,
            ctx_cache: HashMap::default(),
            ctx_serial: 0,
            tex_serial: 0,
            tcache: HashMap::default(),
            clut_gen: 0,
            clut_memo: (u64::MAX, Vec::new()),
            xfers: HashMap::default(),
            skip_transfers: true,
            xfers_skipped: 0,
            xfers_skipped_bytes: 0,
        }
    }

    fn dirty(&mut self) {
        self.ctx = None;
    }


    /// One register write (gs.c's gs_write).
    /// (lane r1) A native draw in the stream's place: PRIM written as the batch's GIF tag writes it (`prim`, when
    /// the tag carries PRE), the context resolved as a kick's would be, the draw handed to the native hook. No
    /// vertex register is written and nothing is kicked here.
    pub fn native(&mut self, prim: Option<u64>, d: &NativeDraw) {
        if let Some(p) = prim {
            self.write(addr::PRIM, p);
        }
        let ctx = self.context();
        if let Some(h) = self.native_hook.as_mut() {
            h(&ctx, d, &mut self.mem, &self.clut);
        }
    }

    pub fn write(&mut self, reg: u8, v: u64) {
        if !(0x01..=0x05).contains(&reg) && reg != 0x0A && reg != 0x0C && reg != 0x0D {
            self.dirty();
        }
        let r = &mut self.regs;
        match reg {
            addr::PRIM => {
                r.prim = v;
                self.nv = 0;
            }
            addr::RGBAQ => {
                r.rgbaq = v;
                self.q = f32::from_bits((v >> 32) as u32);
            }
            addr::ST => r.st = v,
            addr::UV => r.uv = v,
            addr::XYZF2 | addr::XYZF3 => self.vertex(
                bits(v, 0, 16),
                bits(v, 16, 16),
                bits(v, 32, 24),
                bits(v, 56, 8),
                true,
                reg == addr::XYZF2,
            ),
            addr::XYZ2 | addr::XYZ3 => self.vertex(bits(v, 0, 16), bits(v, 16, 16), (v >> 32) as u32, 0, false, reg == addr::XYZ2),
            addr::TEX0_1 | addr::TEX0_2 => {
                r.tex0[(reg - addr::TEX0_1) as usize] = v;
                self.load_clut(v);
            }
            addr::CLAMP_1 | addr::CLAMP_2 => r.clamp[(reg - addr::CLAMP_1) as usize] = v,
            addr::FOG => r.fog = v,
            addr::TEX1_1 | addr::TEX1_2 => r.tex1[(reg - addr::TEX1_1) as usize] = v,
            addr::TEX2_1 | addr::TEX2_2 => {
                // PSM and the CLUT fields of TEX0
                let c = (reg - addr::TEX2_1) as usize;
                let m: u64 = (0x3F << 20) | (0x7_FFFF_FFFF << 37);
                r.tex0[c] = (r.tex0[c] & !m) | (v & m);
                let t = r.tex0[c];
                self.load_clut(t);
            }
            addr::XYOFFSET_1 | addr::XYOFFSET_2 => r.xyoffset[(reg - addr::XYOFFSET_1) as usize] = v,
            addr::PRMODECONT => r.prmodecont = v,
            addr::PRMODE => r.prmode = v,
            addr::TEXCLUT => r.texclut = v,
            addr::TEXA => r.texa = v,
            addr::FOGCOL => r.fogcol = v,
            addr::SCISSOR_1 | addr::SCISSOR_2 => r.scissor[(reg - addr::SCISSOR_1) as usize] = v,
            addr::ALPHA_1 | addr::ALPHA_2 => r.alpha[(reg - addr::ALPHA_1) as usize] = v,
            addr::DIMX => r.dimx = v,
            addr::DTHE => r.dthe = v,
            addr::COLCLAMP => r.colclamp = v,
            addr::TEST_1 | addr::TEST_2 => r.test[(reg - addr::TEST_1) as usize] = v,
            addr::PABE => r.pabe = v,
            addr::FBA_1 | addr::FBA_2 => r.fba[(reg - addr::FBA_1) as usize] = v,
            addr::FRAME_1 | addr::FRAME_2 => r.frame[(reg - addr::FRAME_1) as usize] = v,
            addr::ZBUF_1 | addr::ZBUF_2 => r.zbuf[(reg - addr::ZBUF_1) as usize] = v,
            addr::BITBLTBUF => r.bitbltbuf = v,
            addr::TRXPOS => r.trxpos = v,
            addr::TRXREG => r.trxreg = v,
            addr::TRXDIR => {
                r.trxdir = v;
                self.trx_start();
            }
            // MIPTBP1/2, SCANMSK, TEXFLUSH, HWREG (its data comes as IMAGE), SIGNAL, FINISH,
            // LABEL: nothing in gs.c
            _ => {}
        }
    }

    // ---- the CLUT ---------------------------------------------------------------------------

    /// TEX0's CLUT load (gs.c's load_clut, as its reference load_clut_ref reads it: the memo and
    /// fast paths give the same buffer).
    fn load_clut(&mut self, tex0: u64) {
        let t = Tex0::from(tex0);
        let t8 = t.psm == psm::T8 || t.psm == psm::T8H;
        match t.cld {
            1 => {}
            2 => self.regs.cbp0 = t.cbp as u64,
            3 => self.regs.cbp1 = t.cbp as u64,
            4 => {
                if t.cbp as u64 == self.regs.cbp0 {
                    return;
                }
                self.regs.cbp0 = t.cbp as u64;
            }
            5 => {
                if t.cbp as u64 == self.regs.cbp1 {
                    return;
                }
                self.regs.cbp1 = t.cbp as u64;
            }
            _ => return,
        }
        if !(t8 || psm::is_4bit(t.psm)) {
            return;
        }
        let n = if t8 { 256 } else { 16 };
        self.clut_gen += 1;
        let (cpsm, cbp, csa) = (t.cpsm, t.cbp, t.csa);
        let cpsm16 = if cpsm == 2 { psm::CT16 } else { psm::CT16S };
        for i in 0..n {
            if t.csm != 0 {
                // CSM2: a line, TEXCLUT gives width and offset
                let tc = self.regs.texclut;
                let (cbw, cou, cov) = (bits(tc, 0, 6), bits(tc, 6, 6), bits(tc, 12, 10));
                let (x, y) = ((cou * 16 + i) as i32, cov as i32);
                if cpsm == 0 {
                    self.clut.c32[i as usize] = self.mem.rd(psm::CT32, cbp, cbw, x, y);
                } else {
                    self.clut.c16[i as usize] = self.mem.rd(cpsm16, cbp, cbw, x, y) as u16;
                }
                continue;
            }
            let (x, y) = clut_xy(i, t8);
            if cpsm == 0 {
                let c = self.mem.rd(psm::CT32, cbp, 1, x, y);
                if t8 {
                    self.clut.c32[i as usize] = c;
                } else {
                    self.clut.c32[((csa * 16 + i) & 255) as usize] = c;
                }
            } else {
                let c = self.mem.rd(cpsm16, cbp, 1, x, y) as u16;
                if t8 {
                    self.clut.c16[i as usize] = c;
                } else {
                    self.clut.c16[((csa * 16 + i) & 511) as usize] = c;
                }
            }
        }
    }

    // ---- transfers --------------------------------------------------------------------------

    fn trx_start(&mut self) {
        let r = &self.regs;
        let dir = bits(r.trxdir, 0, 2);
        self.trx.x = 0;
        self.trx.y = 0;
        self.trx.nbits = 0;
        self.trx.active = dir == 0;
        let (sbp, sbw, spsm) = (bits(r.bitbltbuf, 0, 14), bits(r.bitbltbuf, 16, 6), bits(r.bitbltbuf, 24, 6));
        let (dbp, dbw, dpsm) = (bits(r.bitbltbuf, 32, 14), bits(r.bitbltbuf, 48, 6), bits(r.bitbltbuf, 56, 6));
        let (sx, sy) = (bits(r.trxpos, 0, 11) as i32, bits(r.trxpos, 16, 11) as i32);
        let (dx, dy) = (bits(r.trxpos, 32, 11) as i32, bits(r.trxpos, 48, 11) as i32);
        let (w, h) = (bits(r.trxreg, 0, 12) as i32, bits(r.trxreg, 32, 12) as i32);
        if dir == 1 {
            // local -> host, packed in the source's format, the last quadword padded
            let nb = psm::bits(spsm);
            let mask: u64 = (1u64 << nb) - 1;
            let (mut acc, mut nacc) = (0u64, 0u32);
            self.readback.clear();
            for y in 0..h {
                for x in 0..w {
                    let v = self.mem.rd(spsm, sbp, sbw, (sx + x) & 2047, (sy + y) & 2047) as u64 & mask;
                    acc |= v << nacc;
                    nacc += nb;
                    while nacc >= 32 {
                        self.readback.push(acc as u32);
                        acc >>= 32;
                        nacc -= 32;
                    }
                }
            }
            if nacc != 0 {
                self.readback.push(acc as u32);
            }
            while self.readback.len() & 3 != 0 {
                self.readback.push(0);
            }
        }
        if dir == 2 {
            // local -> local, pixel by pixel in raster order
            for y in 0..h {
                for x in 0..w {
                    let v = self.mem.rd(spsm, sbp, sbw, (sx + x) & 2047, (sy + y) & 2047);
                    self.mem.wr(dpsm, dbp, dbw, (dx + x) & 2047, (dy + y) & 2047, v);
                }
            }
        }
        self.dirty();
    }

    #[inline]
    fn trx_pixel(&mut self, v: u32) {
        if !self.trx.active {
            return;
        }
        let t = self.trx;
        let x = (t.dx + t.x) & 2047;
        let y = (t.dy + t.y) & 2047;
        self.mem.wr(t.dpsm, t.dbp, t.dbw, x, y, v);
        self.trx.x += 1;
        if self.trx.x >= t.w {
            self.trx.x = 0;
            self.trx.y += 1;
            if self.trx.y >= t.h {
                self.trx.active = false;
            }
        }
    }

    /// IMAGE data (gs.c's gs_image): quadwords of pixels into the transfer under way.
    pub fn image(&mut self, qw: &[u32]) {
        self.dirty();
        let r = &self.regs;
        let dpsm = bits(r.bitbltbuf, 56, 6);
        let nb = psm::bits(dpsm);
        self.trx.dbp = bits(r.bitbltbuf, 32, 14);
        self.trx.dbw = bits(r.bitbltbuf, 48, 6);
        self.trx.dpsm = dpsm;
        self.trx.dx = bits(r.trxpos, 32, 11) as i32;
        self.trx.dy = bits(r.trxpos, 48, 11) as i32;
        self.trx.w = bits(r.trxreg, 0, 12) as i32;
        self.trx.h = bits(r.trxreg, 32, 12) as i32;
        if self.trx.active && self.trx.y >= self.trx.h {
            self.trx.active = false;
        }
        // whole quadwords of a 32-, 16-, 8- or 4-bit transfer: the pixels in order, each store's
        // touch counted per run of one block (`touch_n`: the counters as single touches leave them)
        let whole = &qw[..qw.len() & !3];
        match nb {
            32 => return self.image_run::<32>(whole),
            16 => return self.image_run::<16>(whole),
            8 => return self.image_run::<8>(whole),
            4 => return self.image_run::<4>(whole),
            _ => {}
        }
        for q in qw.as_chunks::<4>().0 {
            if !self.trx.active {
                break;
            }
            match nb {
                32 => {
                    for &w in q {
                        self.trx_pixel(w);
                    }
                }
                16 => {
                    for &w in q {
                        self.trx_pixel(w & 0xFFFF);
                        self.trx_pixel(w >> 16);
                    }
                }
                8 => {
                    for &w in q {
                        for k in 0..4 {
                            self.trx_pixel((w >> (8 * k)) & 0xFF);
                        }
                    }
                }
                4 => {
                    for &w in q {
                        for k in 0..4 {
                            let b = (w >> (8 * k)) & 0xFF;
                            self.trx_pixel(b & 15);
                            self.trx_pixel(b >> 4);
                        }
                    }
                }
                _ => {
                    // 24: three bytes a pixel, across quadwords
                    for &w in q {
                        for k in 0..4 {
                            self.trx.bits |= ((w >> (8 * k)) & 0xFF) << self.trx.nbits;
                            self.trx.nbits += 8;
                            if self.trx.nbits == 24 {
                                let v = self.trx.bits;
                                self.trx_pixel(v);
                                self.trx.bits = 0;
                                self.trx.nbits = 0;
                            }
                        }
                    }
                }
            }
        }
    }

    /// [`Gs::image`]'s pixels of `NB` bits out of whole quadwords, as `trx_pixel` would store
    /// them one by one: a quadword is taken whole once begun, none after the transfer ends.
    ///
    /// A transfer begun and ended in `words` is skipped when it would change nothing: the same
    /// destination and pixels as one stored before, and every block that one wrote untouched
    /// since (its generation as the store left it) and held by no GPU buffer (`watch_fb`: a
    /// write there makes the back end re-read memory). Each store puts a fixed value at a fixed
    /// place, so memory already holds what the transfer would leave; only the written blocks'
    /// generations do not move (the texture cache then keeps decodes it would have found equal
    /// by their bytes).
    fn image_run<const NB: u32>(&mut self, words: &[u32]) {
        let t = self.trx;
        let per = 32 / NB;
        let npx = t.w.max(0) as u64 * t.h.max(0) as u64;
        // the words the whole transfer takes: whole quadwords
        let need = (npx.div_ceil(per as u64).div_ceil(4) * 4) as usize;
        let whole = self.skip_transfers && t.active && t.x == 0 && t.y == 0 && npx > 0 && words.len() >= need;
        let mut key = None;
        if whole {
            let dest = [t.dpsm, t.dbp, t.dbw, t.dx as u32, t.dy as u32, t.w as u32, t.h as u32];
            let data = &words[..need];
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for &d in dest.iter().chain(data) {
                h = (h ^ d as u64).wrapping_mul(0x0100_0000_01b3);
            }
            if let Some(e) = self.xfers.get(&h)
                && e.dest == dest
                && e.words.as_slice() == data
                && e.blocks
                    .iter()
                    .all(|&(b, g)| self.mem.blkgen[b as usize] == g && !self.mem.is_fb_watched(b))
            {
                (self.trx.x, self.trx.y, self.trx.active) = (0, t.h, false);
                self.xfers_skipped += 1;
                self.xfers_skipped_bytes += npx * NB as u64 / 8;
                return;
            }
            key = Some((h, dest, need));
        }
        let mut written: Vec<u32> = Vec::new();
        self.image_store::<NB>(words, key.is_some().then_some(&mut written));
        if let Some((h, dest, need)) = key {
            written.sort_unstable();
            written.dedup();
            let blocks = written.iter().map(|&b| (b, self.mem.blkgen[b as usize])).collect();
            if self.xfers.len() >= 8192 {
                self.xfers.clear();
            }
            self.xfers.insert(
                h,
                XferEntry {
                    dest,
                    words: words[..need].to_vec(),
                    blocks,
                },
            );
        }
    }

    /// [`Gs::image_run`]'s stores; the blocks touched listed into `blocks` when given.
    fn image_store<const NB: u32>(&mut self, words: &[u32], mut blocks: Option<&mut Vec<u32>>) {
        let t = &mut self.trx;
        let mem = &mut self.mem;
        let (dpsm, dbp, dbw, dx, dy, w, h) = (t.dpsm, t.dbp, t.dbw, t.dx, t.dy, t.w, t.h);
        let (mut x, mut y, mut active) = (t.x, t.y, t.active);
        let (mut blk, mut n) = (u32::MAX, 0u32);
        let per = 32 / NB;
        let mask = if NB == 32 { u32::MAX } else { (1u32 << NB) - 1 };
        // (lane vujit2) the formats of a fixed block layout by row runs (`LocalMem::put_row`): the pixels the loop
        // below stores -- every pixel of the whole quadwords up to the transfer's end -- in its order, each block's
        // stores counted as it counts them (held equal by `tests/image_rows.rs`)
        if active && w > 0 && h > 0 && x < w && y < h && !slow_image() {
            use crate::mem::psm::*;
            let avail = (words.len() & !3) as u64 * per as u64;
            let remain = (h - y) as u64 * w as u64 - x as u64;
            let npx = avail.min(remain);
            let val = |i: u64| (words[(i / per as u64) as usize] >> ((i % per as u64) as u32 * NB)) & mask;
            macro_rules! rows {
                ($p:expr) => {{
                    let mut acc = (blk, n);
                    let mut i = 0u64;
                    while i < npx {
                        let seg = ((w - x) as u64).min(npx - i) as i32;
                        let (mut xa, ya) = ((dx + x) & 2047, (dy + y) & 2047);
                        let mut done = 0;
                        while done < seg {
                            let k = (seg - done).min(2048 - xa);
                            let at = i + done as u64;
                            mem.put_row::<{ $p }>(dbp, dbw, xa, ya, k, |j| val(at + j as u64), &mut acc, &mut blocks);
                            xa = (xa + k) & 2047;
                            done += k;
                        }
                        i += seg as u64;
                        x += seg;
                        if x >= w {
                            x = 0;
                            y += 1;
                            if y >= h {
                                active = false;
                                break;
                            }
                        }
                    }
                    (blk, n) = acc;
                    true
                }};
            }
            let fast = match (NB, dpsm) {
                (32, CT32) => rows!(CT32),
                (32, Z32) => rows!(Z32),
                (16, CT16) => rows!(CT16),
                (16, CT16S) => rows!(CT16S),
                (16, Z16) => rows!(Z16),
                (16, Z16S) => rows!(Z16S),
                (8, T8) => rows!(T8),
                (4, T4) => rows!(T4),
                _ => false,
            };
            if fast {
                mem.touch_n(blk, n);
                (t.x, t.y, t.active) = (x, y, active);
                return;
            }
        }
        'q: for q in words.as_chunks::<4>().0 {
            if !active {
                break;
            }
            for &wd in q {
                for k in 0..per {
                    let v = (wd >> (k * NB)) & mask;
                    if let Some(b) = mem.put(dpsm, dbp, dbw, (dx + x) & 2047, (dy + y) & 2047, v) {
                        if b != blk {
                            mem.touch_n(blk, n);
                            (blk, n) = (b, 0);
                            if let Some(l) = blocks.as_mut() {
                                l.push(b & (crate::mem::NBLOCKS as u32 - 1));
                            }
                        }
                        n += 1;
                    }
                    x += 1;
                    if x >= w {
                        x = 0;
                        y += 1;
                        if y >= h {
                            active = false;
                            break 'q;
                        }
                    }
                }
            }
        }
        mem.touch_n(blk, n);
        (t.x, t.y, t.active) = (x, y, active);
    }

    // ---- vertices ---------------------------------------------------------------------------

    /// PACKED RGBAQ: the colour, with the Q that ST left (gs.c's gs_rgbaq_packed).
    pub fn rgbaq_packed(&mut self, r: u32, g: u32, b: u32, a: u32) {
        self.regs.rgbaq = r as u64 | (g as u64) << 8 | (b as u64) << 16 | (a as u64) << 24 | (self.q.to_bits() as u64) << 32;
    }
    /// PACKED ST: S and T, and Q into the internal Q (gs.c's gs_st_packed).
    pub fn st_packed(&mut self, s: u32, t: u32, q: u32) {
        self.regs.st = s as u64 | (t as u64) << 32;
        self.q = f32::from_bits(q);
    }

    /// A vertex: XYZ(F)2 kicks, XYZ(F)3 does not (gs.c's gs_vertex_packed).
    pub fn vertex(&mut self, x: u32, y: u32, z: u32, f: u32, has_f: bool, kick: bool) {
        let r = &self.regs;
        let ty = bits(r.prim, 0, 3);
        let mut v = Vtx {
            x: x as i32,
            y: y as i32,
            z,
            f: if has_f { f } else { bits(r.fog, 56, 8) },
            r: bits(r.rgbaq, 0, 8),
            g: bits(r.rgbaq, 8, 8),
            b: bits(r.rgbaq, 16, 8),
            a: bits(r.rgbaq, 24, 8),
            s: f32::from_bits(r.st as u32),
            t: f32::from_bits((r.st >> 32) as u32),
            q: self.q,
            u: bits(r.uv, 0, 14),
            v: bits(r.uv, 16, 14),
        };
        if v.q == 0.0 || v.q.is_nan() {
            v.q = 1.0; // Q 0 (or NaN): no perspective divide
        }
        if self.nv < 3 {
            self.vq[self.nv] = v;
            self.nv += 1;
        } else {
            self.vq[0] = self.vq[1];
            self.vq[1] = self.vq[2];
            self.vq[2] = v;
        }
        match ty {
            0 => {
                if kick {
                    let a = self.vq[self.nv - 1];
                    self.kick(Kind::Point, [a, a, a]);
                }
                self.nv = 0;
            }
            1 => {
                if self.nv == 2 {
                    if kick {
                        self.kick(Kind::Line, [self.vq[0], self.vq[1], self.vq[1]]);
                    }
                    self.nv = 0;
                }
            }
            2 => {
                if self.nv == 2 {
                    if kick {
                        self.kick(Kind::Line, [self.vq[0], self.vq[1], self.vq[1]]);
                    }
                    self.vq[0] = self.vq[1];
                    self.nv = 1;
                }
            }
            3 => {
                if self.nv == 3 {
                    if kick {
                        self.kick(Kind::Triangle, self.vq);
                    }
                    self.nv = 0;
                }
            }
            4 => {
                if self.nv == 3 {
                    if kick {
                        self.kick(Kind::Triangle, self.vq);
                    }
                    self.vq[0] = self.vq[1];
                    self.vq[1] = self.vq[2];
                    self.nv = 2;
                }
            }
            5 => {
                if self.nv == 3 {
                    if kick {
                        self.kick(Kind::Triangle, self.vq);
                    }
                    self.vq[1] = self.vq[2];
                    self.nv = 2;
                }
            }
            6 => {
                if self.nv == 2 {
                    if kick {
                        self.kick(Kind::Sprite, [self.vq[0], self.vq[1], self.vq[1]]);
                    }
                    self.nv = 0;
                }
            }
            _ => self.nv = 0,
        }
    }

    // ---- the draw context and the texture cache ------------------------------------------------

    /// The context a primitive kicked now is drawn with (gs.c's setup), kept until a register,
    /// a transfer or a write into a texture's blocks changes it.
    pub fn context(&mut self) -> Arc<DrawCtx> {
        if let Some(c) = &self.ctx
            && self.ctx_epoch == self.mem.watch_epoch
        {
            return c.clone();
        }
        // (lane r1) a context made before from the same registers and memory: that one again (each kick's GIF tag
        // writes PRIM, a select rewrites ALPHA_1 and TEX0, and a SEAL's parts alternate between a few: a new context
        // each time cost the back end its per-context caches -- ~1,200 kicks a frame on M51 --play)
        let mut key = self.regs.to_array();
        key[3..7].fill(0);
        let key = (key, self.mem.watch_epoch, self.mem.fb_watch_gen);
        if let Some(c) = self.ctx_cache.get(&key) {
            let c = c.clone();
            self.ctx = Some(c.clone());
            self.ctx_epoch = self.mem.watch_epoch;
            return c;
        }
        let c = Arc::new(self.setup());
        self.ctx = Some(c.clone());
        self.ctx_epoch = self.mem.watch_epoch;
        if self.ctx_cache.len() >= 256 {
            self.ctx_cache.clear();
        }
        self.ctx_cache.insert(key, c.clone());
        c
    }

    fn setup(&mut self) -> DrawCtx {
        let r = &self.regs;
        let attr = if bits(r.prmodecont, 0, 1) != 0 { r.prim } else { r.prmode };
        let c = bits(attr, 9, 1) as usize;
        let mut p = DrawCtx {
            prim: bits(r.prim, 0, 11),
            ctxt: c as u32,
            iip: bits(attr, 3, 1) != 0,
            tme: bits(attr, 4, 1) != 0,
            fge: bits(attr, 5, 1) != 0,
            abe: bits(attr, 6, 1) != 0,
            fst: bits(attr, 8, 1) != 0,
            fbp: bits(r.frame[c], 0, 9) * 32,
            fbw: bits(r.frame[c], 16, 6),
            fpsm: bits(r.frame[c], 24, 6),
            fbmsk: (r.frame[c] >> 32) as u32,
            zbp: bits(r.zbuf[c], 0, 9) * 32,
            zpsm: bits(r.zbuf[c], 24, 4) | 0x30,
            zmsk: bits(r.zbuf[c], 32, 1) != 0,
            ate: bits(r.test[c], 0, 1) != 0,
            atst: bits(r.test[c], 1, 3),
            aref: bits(r.test[c], 4, 8),
            afail: bits(r.test[c], 12, 2),
            date: bits(r.test[c], 14, 1) != 0,
            datm: bits(r.test[c], 15, 1),
            zte: bits(r.test[c], 16, 1) != 0,
            ztst: bits(r.test[c], 17, 2),
            a_a: bits(r.alpha[c], 0, 2),
            a_b: bits(r.alpha[c], 2, 2),
            a_c: bits(r.alpha[c], 4, 2),
            a_d: bits(r.alpha[c], 6, 2),
            fix: bits(r.alpha[c], 32, 8),
            pabe: bits(r.pabe, 0, 1) != 0,
            fba: bits(r.fba[c], 0, 1) != 0,
            colclamp: bits(r.colclamp, 0, 1) != 0,
            dthe: bits(r.dthe, 0, 1) != 0,
            dimx: [[0; 4]; 4],
            scx0: bits(r.scissor[c], 0, 11) as i32,
            scx1: bits(r.scissor[c], 16, 11) as i32,
            scy0: bits(r.scissor[c], 32, 11) as i32,
            scy1: bits(r.scissor[c], 48, 11) as i32,
            ofx: bits(r.xyoffset[c], 0, 16) as i32,
            ofy: bits(r.xyoffset[c], 32, 16) as i32,
            fogr: bits(r.fogcol, 0, 8),
            fogg: bits(r.fogcol, 8, 8),
            fogb: bits(r.fogcol, 16, 8),
            zmax: 0,
            tex: TexCtx::default(),
            texture: None,
            serial: 0,
        };
        for i in 0..16 {
            let d = bits(r.dimx, i * 4, 3) as i32;
            p.dimx[(i / 4) as usize][(i % 4) as usize] = if d & 4 != 0 { d - 8 } else { d };
        }
        p.zmax = match p.zpsm {
            psm::Z32 => 0xFFFF_FFFF,
            psm::Z24 => 0xFF_FFFF,
            _ => 0xFFFF,
        };
        if p.tme {
            let (t0, cl, t1) = (r.tex0[c], r.clamp[c], r.tex1[c]);
            let mut t = TexCtx {
                tbp: bits(t0, 0, 14),
                tbw: bits(t0, 14, 6),
                psm: bits(t0, 20, 6),
                tw: bits(t0, 26, 4).min(10),
                th: bits(t0, 30, 4).min(10),
                tcc: bits(t0, 34, 1),
                tfx: bits(t0, 35, 2),
                cpsm: bits(t0, 51, 4),
                wms: bits(cl, 0, 2),
                wmt: bits(cl, 2, 2),
                minu: bits(cl, 4, 10),
                maxu: bits(cl, 14, 10),
                minv: bits(cl, 24, 10),
                maxv: bits(cl, 34, 10),
                ta0: bits(r.texa, 0, 8),
                aem: bits(r.texa, 15, 1),
                ta1: bits(r.texa, 32, 8),
                linear: bits(t1, 5, 1) != 0,
            };
            if psm::is_4bit(t.psm) {
                t.cpsm |= bits(t0, 56, 5) << 8;
            }
            p.tex = t;
            p.texture = if self.gpu_fb_textures
                && !self.rasterize
                && self.sampler_script.is_none()
                && self.draws.is_none()
                && self.fb_touched(&t)
            {
                None
            } else {
                Some(self.texture(&t))
            };
        }
        self.ctx_serial += 1;
        p.serial = self.ctx_serial;
        p
    }

    fn clut_hash(&mut self, t: &TexCtx) -> u64 {
        if !psm::is_indexed(t.psm) {
            return 0;
        }
        // (lane vujit3) kept per CLUT load: the hash was 256 steps for every texture looked up
        let sel = psm::is_4bit(t.psm) as u32 | (((t.cpsm >> 8) & 31) << 1) | ((t.cpsm & 0xFF) << 8);
        if self.clut_memo.0 != self.clut_gen {
            self.clut_memo = (self.clut_gen, Vec::new());
        }
        if let Some(&(_, h)) = self.clut_memo.1.iter().find(|e| e.0 == sel) {
            return h;
        }
        let h = self.clut_hash_of(t);
        self.clut_memo.1.push((sel, h));
        h
    }
    fn clut_hash_of(&self, t: &TexCtx) -> u64 {
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        let mut mix = |v: u32| h = (h ^ v as u64).wrapping_mul(0x0100_0000_01B3);
        if psm::is_4bit(t.psm) {
            let base = ((t.cpsm >> 8) & 31) * 16;
            for i in 0..16 {
                let j = base + i;
                mix(if t.cpsm & 0xFF == 0 {
                    self.clut.c32[(j & 255) as usize]
                } else {
                    self.clut.c16[(j & 511) as usize] as u32
                });
            }
        } else {
            for i in 0..256 {
                mix(if t.cpsm & 0xFF == 0 {
                    self.clut.c32[i]
                } else {
                    self.clut.c16[i] as u32
                });
            }
        }
        h
    }

    /// (lane r0) Whether texture `t` reads a block a GPU buffer holds (kept per texture while no block is newly held).
    fn fb_touched(&mut self, t: &TexCtx) -> bool {
        let key = (t.tbp, t.tbw, t.psm, t.tw, t.th);
        let g = self.mem.fb_watch_gen;
        if let Some(&(eg, v)) = self.fb_touch.get(&key)
            && eg == g
        {
            return v;
        }
        let v = crate::tex::blocks(t)
            .iter()
            .any(|&b| self.mem.is_fb_watched(b));
        self.fb_touch.insert(key, (g, v));
        v
    }

    /// The decoded texture for a context: cached by its fields, the CLUT entries it reads and
    /// its blocks' generations (every write moves them, drawing included -- unlike gs.c, whose
    /// cache sees transfers only).
    pub fn texture(&mut self, t: &TexCtx) -> Arc<Texture> {
        let key = TexKey {
            tex: TexCtxKey {
                tbp: t.tbp,
                tbw: t.tbw,
                psm: t.psm,
                tw: t.tw,
                th: t.th,
                cpsm: t.cpsm,
                ta0: t.ta0,
                ta1: t.ta1,
                aem: t.aem,
            },
            clut: self.clut_hash(t),
        };
        if let Some(e) = self.tcache.get_mut(&key) {
            if e.epoch == self.mem.watch_epoch {
                return e.tex.clone();
            }
            if e.gens.iter().all(|&(b, g)| self.mem.blkgen[b as usize] == g) {
                e.epoch = self.mem.watch_epoch;
                return e.tex.clone();
            }
            if blocks_sig(&self.mem, &e.gens) == e.sig {
                for g in e.gens.iter_mut() {
                    g.1 = self.mem.blkgen[g.0 as usize];
                }
                e.epoch = self.mem.watch_epoch;
                return e.tex.clone();
            }
        }
        let px = crate::tex::decode(&self.mem, &self.clut, t);
        self.stats.decodes += 1;
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.tex_serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tex = Arc::new(Texture {
            w: t.width(),
            h: t.height(),
            px,
            serial: self.tex_serial,
        });
        let bl = crate::tex::blocks(t);
        for &b in &bl {
            self.mem.watch(b);
        }
        let gens: Vec<(u32, u32)> = bl.iter().map(|&b| (b, self.mem.blkgen[b as usize])).collect();
        let sig = blocks_sig(&self.mem, &gens);
        if self.tcache.len() > 4096 {
            self.tcache.clear();
        }
        self.tcache.insert(
            key,
            TexEntry {
                gens,
                epoch: self.mem.watch_epoch,
                tex: tex.clone(),
                sig,
            },
        );
        tex
    }

    fn kick(&mut self, kind: Kind, v: [Vtx; 3]) {
        let mut ctx = self.context();
        let n = self.stats.kicks;
        if let Some(s) = self.sampler_script.as_mut() {
            ctx = s.apply(n, ctx);
        }
        if let Some(h) = self.kick_hook.as_mut() {
            h(n, kind, &ctx, &v, &mut self.mem, &self.clut);
        }
        if self.rasterize {
            let epoch = self.mem.watch_epoch;
            self.mem.drawing = true;
            crate::soft::draw(&mut self.mem, &mut self.stats, &ctx, kind, &v);
            self.mem.drawing = false;
            if self.mem.watch_epoch != epoch {
                self.stats.drawn_into_texture += 1;
            }
        }
        if let Some(d) = self.draws.as_mut() {
            d.push(Draw { kind, ctx, v });
        }
        self.stats.kicks += 1;
    }

    // ---- the GIF in front (gif.c) ---------------------------------------------------------------

    /// A register as a GIF path delivers it: SIGNAL/FINISH are the EE's business (nothing here).
    fn gif_reg(&mut self, reg: u8, v: u64) {
        self.write(reg, v);
    }

    /// One PACKED quadword for register descriptor `r` (gif.c's packed).
    fn packed(&mut self, r: u32, d: &[u32]) {
        match r {
            0x00 => self.write(addr::PRIM, (d[0] & 0x7FF) as u64),
            0x01 => self.rgbaq_packed(d[0] & 0xFF, d[1] & 0xFF, d[2] & 0xFF, d[3] & 0xFF),
            0x02 => self.st_packed(d[0], d[1], d[2]),
            0x03 => self.write(addr::UV, (d[0] & 0x3FFF) as u64 | ((d[1] & 0x3FFF) as u64) << 16),
            0x04 | 0x0C => {
                // XYZF2 (ADC, bit 111, makes it XYZF3)
                self.vertex(
                    d[0] & 0xFFFF,
                    d[1] & 0xFFFF,
                    (d[2] >> 4) & 0xFF_FFFF,
                    (d[3] >> 4) & 0xFF,
                    true,
                    r == 0x04 && (d[3] >> 15) & 1 == 0,
                )
            }
            0x05 | 0x0D => self.vertex(d[0] & 0xFFFF, d[1] & 0xFFFF, d[2], 0, false, r == 0x05 && (d[3] >> 15) & 1 == 0),
            0x0A => self.write(addr::FOG, (((d[3] >> 4) & 0xFF) as u64) << 56),
            0x0E => self.gif_reg((d[2] & 0xFF) as u8, (d[1] as u64) << 32 | d[0] as u64),
            0x0F => {}
            _ => self.write(r as u8, d[0] as u64 | (d[1] as u64) << 32),
        }
    }

    fn next_tag(&mut self, p: usize, t: [u32; 4]) {
        let g = &mut self.paths[p];
        g.nloop = t[0] & 0x7FFF;
        g.nloop0 = g.nloop;
        g.eop = (t[0] >> 15) & 1;
        g.flg = (t[1] >> 26) & 3;
        g.nreg = (t[1] >> 28) & 0xF;
        if g.nreg == 0 {
            g.nreg = 16;
        }
        g.regs = (t[3] as u64) << 32 | t[2] as u64;
        g.reg_i = 0;
        g.nq = 0;
        g.in_tag = g.nloop != 0;
        if let Some(l) = self.tag_log.as_mut() {
            l.push((p as u32, t));
        }
        if self.paths[p].flg == 0 && (t[1] >> 14) & 1 != 0 {
            // PRE: the tag's PRIM (bits 47-57)
            self.write(addr::PRIM, (((t[1] as u64) << 32 | t[0] as u64) >> 47) & 0x7FF);
        }
    }

    /// Words on a GIF path (gif.c's gif_feed).
    pub fn gif_feed(&mut self, p: usize, w: &[u32]) {
        if let Some(l) = self.feed_log.as_mut() {
            l.push((p as u8, w.to_vec()));
        }
        let mut i = 0;
        while i < w.len() {
            let g = &mut self.paths[p];
            // IMAGE at a quadword's start: every whole quadword of the tag here in one call (the
            // held quadword left as the last one, as word by word leaves it)
            if g.in_tag && g.flg >= 2 && g.nq == 0 && w.len() - i >= 4 {
                let n = (g.nloop as usize).min((w.len() - i) / 4);
                let qs = &w[i..i + 4 * n];
                g.q.copy_from_slice(&qs[qs.len() - 4..]);
                g.nloop -= n as u32;
                if g.nloop == 0 {
                    g.in_tag = false;
                }
                i += 4 * n;
                self.image(qs);
                continue;
            }
            let word = w[i];
            i += 1;
            g.q[g.nq as usize] = word;
            g.nq += 1;
            if !g.in_tag {
                if g.nq == 4 {
                    let q = g.q;
                    g.nq = 0;
                    self.next_tag(p, q);
                }
                continue;
            }
            if g.flg == 1 {
                // REGLIST: 64 bits a register
                if g.nq < 2 {
                    continue;
                }
                g.nq = 0;
                if g.nloop == 0 {
                    // the padding doubleword of an odd count
                    g.in_tag = false;
                    continue;
                }
                let r = ((g.regs >> (4 * g.reg_i)) & 0xF) as u8;
                let v = (g.q[1] as u64) << 32 | g.q[0] as u64;
                g.reg_i += 1;
                if g.reg_i == g.nreg {
                    g.reg_i = 0;
                    g.nloop -= 1;
                    if g.nloop == 0 && (g.nreg * g.nloop0) & 1 == 0 {
                        g.in_tag = false; // even: ends on a quadword
                    }
                }
                if r != 0x0E && r != 0x0F {
                    self.gif_reg(r, v);
                }
                continue;
            }
            if g.nq < 4 {
                continue;
            }
            g.nq = 0;
            let q = g.q;
            if g.flg == 0 {
                let r = ((g.regs >> (4 * g.reg_i)) & 0xF) as u32;
                g.reg_i += 1;
                if g.reg_i == g.nreg {
                    g.reg_i = 0;
                    g.nloop -= 1;
                    if g.nloop == 0 {
                        g.in_tag = false;
                    }
                }
                self.packed(r, &q);
            } else {
                // IMAGE: one quadword a loop
                g.nloop -= 1;
                if g.nloop == 0 {
                    g.in_tag = false;
                }
                self.image(&q);
            }
        }
    }

    /// PATH1's parser set back at an XGKICK (gif.c's gif_path1_kick).
    pub fn path1_kick(&mut self) {
        self.paths[1] = GifPath::default();
    }
    /// GIF CTRL RST: every path's parser set back.
    pub fn gif_reset(&mut self) {
        self.paths = [GifPath::default(); 4];
    }
}

/// The CSM1 source position of CLUT entry i: 16x16 for 8-bit with the entries' swizzle (bits 3
/// and 4 swapped), 8x2 for 4-bit.
pub fn clut_xy(i: u32, t8: bool) -> (i32, i32) {
    if t8 {
        let j = if crate::planted(1) {
            i
        } else {
            (i & 0xE7) | ((i & 8) << 1) | ((i & 16) >> 1)
        };
        ((j & 15) as i32, (j >> 4) as i32)
    } else {
        ((i & 7) as i32, (i >> 3) as i32)
    }
}

/// (tests) [`Gs::image`] stores by its pixel loop only, not by row runs (`tests/image_rows.rs`'s reference).
#[doc(hidden)]
pub static SLOW_IMAGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn slow_image() -> bool {
    SLOW_IMAGE.load(std::sync::atomic::Ordering::Relaxed)
}
