//! A world's frame, end to end on this side: `pkt` builds the frame's per-visual packets (the
//! camera's Update and block, the pipe's walk, every VuUpdate, the alpha pass -- what op 15
//! covers), `pkt::vif::stream` walks each group's kicks into the VIF1 stream as the DMAC drains the
//! MFIFO, the pointer words are made concrete ([`Reloc`]), `vu::Vif1` feeds VU1, which runs the
//! game's own microcode and XGKICKs GIF packets onto PATH1, and `gs::Gs` takes them -- its kick
//! hook is where a GPU back end (`render::GpuGs`) draws. Around the world the GS environment zVid
//! sets each frame ([`crate::zvid`]): RenderWorld's FOGCOL and clear colour, zVid_Swap's buffer
//! swap, display registers and frame restore (set-up and clear sprite).
//!
//! What op 15 leaves out the frame leaves out too (its header): light maps, shadow casters, mesh
//! models (skinned characters), the grid's cells and their clutter, the LOD filter.
//!
//! Textures are not uploaded here: CTexManager's uploads are another lane's ([`TextureSource`] is
//! the seam: the GIF PATH3 words of a frame's uploads, fed ahead of its draws). Until it lands a
//! textured primitive samples whatever GS memory holds where its TEX0 points.

use crate::vu1init;
use crate::zvid::{self, ZVid};
use gamez::world::{Assets, World};
use gs::Gs;
use overlay::Overlays;
use pkt::frame::{Frame, Rec};
use pkt::spr::{Ptr, Q, Word};
use std::collections::HashMap;
use vu::{RunResult, Vif1, VifHost, Vu1, VuError};

/// The seam for CTexManager's uploads: the GIF words (PATH3, as `sceDmaSend` on the GIF channel
/// sends a texture block's chain) a frame needs in GS memory before it draws, given the frame's
/// world. The default sends nothing.
pub trait TextureSource {
    fn uploads(&mut self, world: &World, assets: &Assets) -> Vec<u32>;
}

/// No uploads (textures sample whatever GS memory holds).
pub struct NoTextures;
impl TextureSource for NoTextures {
    fn uploads(&mut self, _: &World, _: &Assets) -> Vec<u32> {
        Vec::new()
    }
}

/// Host pointers made concrete. The packets carry the port's (and the console's) addresses of
/// things this side holds as values: an archive's data, a texture's select block, the texture
/// object, a blend list's copy, the saved selects' static. Most reach VIF1 only as DMA `ref`
/// addresses, consumed by the walk; the rest are data words VU1 copies into its GIF packets, and
/// there -- measured disc-wide by tests/endtoend.rs, which runs every frame from two different
/// bases and finds which XGKICK words move: 69,756 words in 1.32 M packets -- every one lands in
/// a GIF tag's word 3 (REGS 8-15) of a tag with NREG <= 8, which the GIF never reads (`texture
/// this` in the select's tag: `m_gifSelect->u32[3] = this`). So any consistent addresses do. One
/// base per archive, per texture block and for the saved static; one value per texture and per
/// blend copy.
#[derive(Clone, Debug, Default)]
pub struct Reloc {
    pub base: HashMap<(u8, u32), u32>,
    next: u32,
    start: u32,
    /// `Word::Unknown` words sent (see [`Pipeline::frame`]).
    pub unknown: u64,
}

impl Reloc {
    /// Bases handed out from `start` upward, 1 MiB apart (no archive or block is larger).
    pub fn with_base(start: u32) -> Reloc {
        Reloc {
            start,
            ..Default::default()
        }
    }

    fn key(p: &Ptr) -> ((u8, u32), u32) {
        match *p {
            Ptr::Mdl { mdl, pos } => ((0, mdl as u32), pos),
            Ptr::TexBlock { tex, off } => ((1, tex), off),
            Ptr::TexThis(t) => ((2, t), 0),
            Ptr::Blend { mdl, pos } => ((3, (mdl as u32) << 24 | pos), 0),
            Ptr::Saved(off) => ((4, 0), off),
        }
    }

    /// A word's value: a pointer by its base (made at first sight).
    ///
    /// `Word::Unknown` (the specular frame's 16 words a visual: `func_00307700` crosses with an
    /// `up` two of whose lanes are the EE stack's leftovers, which no data describes) is sent as
    /// 0 and counted: the picture from that visual on is this side's choice, not the game's, and
    /// the end-to-end check stops at the first such word.
    pub fn concrete(&mut self, w: Word) -> u32 {
        match w {
            Word::V(v) => v,
            Word::Unknown => {
                self.unknown += 1;
                0
            }
            Word::P(p) => {
                let (k, off) = Reloc::key(&p);
                let start = if self.start == 0 { 0x0200_0000 } else { self.start };
                let b = match self.base.get(&k) {
                    Some(&b) => b,
                    None => {
                        let b = start + self.next * 0x10_0000;
                        self.next += 1;
                        self.base.insert(k, b);
                        b
                    }
                };
                b.wrapping_add(off)
            }
        }
    }
}

/// What a frame did.
#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    /// Kick groups fed (the camera block, each set-up and visual).
    pub groups: u32,
    pub vif_words: u64,
    pub launches: u32,
    pub xgkicks: u32,
    pub gif_qw: u64,
    pub vu_pairs: u64,
    pub direct_words: u64,
    pub visuals: u32,
    pub alpha: u32,
    pub unknown_words: u64,
    /// The pipe's refusal, if it stopped there (the frame drawn up to it).
    pub refused: Option<String>,
    /// VU1 errors (the launch's packets up to it dropped).
    pub vu_errors: u32,
    /// Seconds in: the packet build, VIF+VU1, the GS (with its kick hook).
    pub t_pkt: f64,
    pub t_vu: f64,
    pub t_gs: f64,
}

/// VIF1's outward side: XGKICKs onto PATH1 and DIRECT onto PATH2 of a GS, in the order they
/// happen; optionally the packets kept too.
struct ToGs<'a> {
    gs: &'a mut Gs,
    keep: Option<&'a mut Vec<(u32, Vec<[u32; 4]>)>>,
    st: &'a mut FrameStats,
    t_gs: f64,
}

impl VifHost for ToGs<'_> {
    fn after_launch(&mut self, _vu: &mut Vu1, r: Result<RunResult, VuError>) {
        self.st.launches += 1;
        let r = match r {
            Ok(r) => r,
            Err(_) => {
                self.st.vu_errors += 1;
                return;
            }
        };
        self.st.vu_pairs += r.steps as u64;
        let t = std::time::Instant::now();
        for p in &r.kicks {
            self.st.xgkicks += 1;
            self.st.gif_qw += p.data.len() as u64;
            self.gs.path1_kick();
            let words: Vec<u32> = p.data.iter().flatten().copied().collect();
            self.gs.gif_feed(1, &words);
        }
        self.t_gs += t.elapsed().as_secs_f64();
        if let Some(k) = self.keep.as_mut() {
            k.extend(r.kicks.into_iter().map(|p| (p.qw, p.data)));
        }
    }
    fn direct(&mut self, words: &[u32]) {
        self.st.direct_words += words.len() as u64;
        self.gs.gif_feed(2, words);
    }
}

/// The frame's kick groups in the order the port feeds them (op 15's record order): the camera
/// block, then each drawn visual's set-up (the lights' packet) and its kicks, each translucent
/// visual's likewise; up to a refusal.
pub fn groups<'f>(fr: &'f Frame, block: &'f [Vec<Q>]) -> (Vec<&'f [Vec<Q>]>, Option<String>) {
    let mut g: Vec<&[Vec<Q>]> = vec![block];
    for r in &fr.recs {
        match r {
            Rec::Visual {
                setup, kicks, state: 1, ..
            } => {
                if let Some(s) = setup {
                    g.push(&s.kicks);
                }
                g.push(kicks);
            }
            Rec::Alpha { setup, kicks, .. } => {
                g.push(setup);
                g.push(kicks);
            }
            Rec::Refused(why) => return (g, Some(why.clone())),
            _ => {}
        }
    }
    (g, None)
}

/// The engine's renderer state across frames.
pub struct Pipeline {
    pub vif: Vif1,
    pub vu: Vu1,
    pub gs: Gs,
    pub zvid: ZVid,
    pub reloc: Reloc,
    /// op 15's flags for the pipe's walk: 1 drop what the FOV test puts all outside (RenderNode
    /// does), 2 the landmarks too. Both by default.
    pub walk_flags: u32,
    pub textures: Box<dyn TextureSource>,
    /// Keep every XGKICK packet of the last frame (for checks).
    pub keep_kicks: bool,
    pub kicks: Vec<(u32, Vec<[u32; 4]>)>,
    /// With `keep_kicks`: per group fed, where its XGKICKs start in `kicks` and whether its
    /// stream held a word this side cannot know.
    pub group_marks: Vec<(usize, bool)>,
}

impl Pipeline {
    /// The engine's start-up as far as VU1 and the GS go: zRndrInit (VU1's fill and microcode),
    /// zVid's initcode on PATH3, and the first frame's restore (st_core's first `zVid_Swap(false,
    /// true)`: the clear colour still the image's, black).
    pub fn new(ovl: &Overlays) -> Result<Pipeline, String> {
        let mut gs = Gs::new();
        let (vif, vu) = vu1init::start(ovl, &mut vu::NoHost).map_err(|e| format!("VU1's start-up: {e:?}"))?;
        let zvid = ZVid::new(ovl).ok_or("zVid's packets are not in the image")?;
        gs.gif_feed(3, &zvid.init_packet());
        let mut p = Pipeline {
            vif,
            vu,
            gs,
            zvid,
            reloc: Reloc::default(),
            walk_flags: 3,
            textures: Box::new(NoTextures),
            keep_kicks: false,
            kicks: Vec::new(),
            group_marks: Vec::new(),
        };
        let w = p.zvid.swap(false, true);
        let mut st = FrameStats::default();
        p.feed(&w, &mut st);
        Ok(p)
    }

    fn feed(&mut self, words: &[u32], st: &mut FrameStats) -> f64 {
        let keep = if self.keep_kicks { Some(&mut self.kicks) } else { None };
        let mut h = ToGs {
            gs: &mut self.gs,
            keep,
            st,
            t_gs: 0.0,
        };
        self.vif.feed(words, &mut self.vu, &mut h);
        h.t_gs
    }

    /// One frame: the camera `matrix` (rows; the node's m_matrix), its horizontal FOV in degrees
    /// (<= 0 the map's), the regions it may see (0 the outdoors alone). RenderWorld's FOGCOL and
    /// clear colour, the textures' uploads, the world's packets through VIF1/VU1 into the GS, then
    /// zVid_Swap(true, true): the drawn buffer displayed and the next one restored and cleared.
    pub fn frame(&mut self, world: &World, assets: &Assets, matrix: &[f32; 16], hfov: f32, regions: u32) -> FrameStats {
        let mut st = FrameStats::default();
        self.kicks.clear();
        self.group_marks.clear();
        let t0 = std::time::Instant::now();
        let mut fr = match Frame::new(world, assets, matrix, hfov, regions) {
            Ok(f) => f,
            Err(why) => {
                st.refused = Some(why);
                return st;
            }
        };
        let (block, _, _) = fr.render(self.walk_flags, 0, -1);
        st.t_pkt = t0.elapsed().as_secs_f64();
        // RenderWorld's prelude, GS side: the fog colour as FOGCOL and the next clear's colour
        let rgb = zvid::fog_rgb(fr.cam.fog_color(), fr.st.lens);
        let fogcol = (rgb[2] as u64) << 16 | (rgb[0] as u64 | (rgb[1] as u64) << 8);
        let up = self.textures.uploads(world, assets);
        let t1 = std::time::Instant::now();
        if !up.is_empty() {
            self.gs.gif_feed(3, &up);
        }
        let w = zvid::set_gs_reg(61, fogcol);
        let mut t_gs = self.feed(&w, &mut st);
        st.t_gs += t1.elapsed().as_secs_f64();
        self.zvid.clear_color(rgb);
        let (gr, refused) = groups(&fr, &block);
        st.refused = refused;
        for r in &fr.recs {
            match r {
                Rec::Visual { state: 1, .. } => st.visuals += 1,
                Rec::Alpha { .. } => st.alpha += 1,
                _ => {}
            }
        }
        let t2 = std::time::Instant::now();
        let before = self.reloc.unknown;
        for g in gr {
            t_gs += self.feed_group(world, assets, g, &mut st);
        }
        st.unknown_words = self.reloc.unknown - before;
        let w = self.zvid.swap(true, true);
        t_gs += self.feed(&w, &mut st);
        st.t_vu = t2.elapsed().as_secs_f64() - t_gs;
        st.t_gs += t_gs;
        st
    }

    /// One kick group (`groups`' order) walked into its VIF1 stream, its pointers made
    /// concrete, fed to VIF1/VU1 and the GS. The seconds the GS took.
    pub fn feed_group(&mut self, world: &World, assets: &Assets, g: &[Vec<Q>], st: &mut FrameStats) -> f64 {
        st.groups += 1;
        let Ok(stream) = pkt::vif::stream(world, assets, g) else {
            // a tag or address the walk does not take: the port's walk refuses it too (op 15's
            // status -1/-2) and feeds nothing
            if self.keep_kicks {
                self.group_marks.push((self.kicks.len(), false));
            }
            return 0.0;
        };
        if self.keep_kicks {
            self.group_marks.push((self.kicks.len(), stream.contains(&Word::Unknown)));
        }
        let words: Vec<u32> = stream.iter().map(|w| self.reloc.concrete(*w)).collect();
        st.vif_words += words.len() as u64;
        self.feed(&words, st)
    }

    /// The displayed frame's rectangle (DISPFB2/DISPLAY2 as the swap left them).
    pub fn display(&self) -> Option<gs::display::DisplayRect> {
        gs::display::rect(&self.zvid.privr)
    }
}
