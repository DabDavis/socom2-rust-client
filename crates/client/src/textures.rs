//! The texture manager behind the pipeline's seam: `texmgr::TexManager` (CTexManager as a world's
//! LoadWorld leaves it, held to oracle op 16) driven by RenderWorld's FIFO commands -- a buffer's
//! `Load(false)` (its chain's GIF quadwords for PATH3) and `UpdateTextureSelects` (the selects
//! rewritten: TEX0's TBP0/CBP and MIPTBP at the textures' new places), each select then read by
//! `TexManager::select` for the packets (`pkt::frame::Selects`, by `lib << 16 | index`).
//!
//! TexBufParams: a mission's load reads dyntex.rdr's `boundaries` out of the map's READERM.ZAR
//! (`gamez::world::dyntex_boundary`: MP1 0.25, M51 0.24), held to the oracle by texmgr's tests
//! with `TEXMGR_MISSION=1` (op 20 registers the archive as UpdateMissionArchive does); `None` the
//! constructor's (0.2, 0.6, 0.4, 0.8) -- or, in a running game, the last map's (a static).

use crate::pipeline::TextureSource;
use gamez::world::Assets;
use pkt::frame::Selects;
use std::rc::Rc;
use texmgr::{Refused, TexManager};

pub struct TexMgr {
    pub m: TexManager,
    selects: Rc<Selects>,
    /// What the manager refused, in order (a load or signal that could not be followed).
    pub refused: Vec<(&'static str, usize, Refused)>,
    /// A load whose chain reads past its data (`TexManager::gif` None).
    pub bad_chains: u64,
}

impl TexMgr {
    /// The manager as LoadWorld leaves it; `boundary` dyntex.rdr's (see the module's header).
    pub fn new(assets: &Assets, boundary: Option<f32>) -> Result<TexMgr, Refused> {
        Ok(TexMgr {
            m: TexManager::new(assets, boundary)?,
            selects: Rc::new(Selects::new()),
            refused: vec![],
            bad_chains: 0,
        })
    }

    fn refresh(&mut self, assets: &Assets, buf: usize) {
        let mut s = (*self.selects).clone();
        for &t in &self.m.buffers[buf].texs {
            if let Some((l, i)) = self.m.tex[t].lib
                && let Some(sel) = self.m.select(assets, t)
            {
                s.insert((l as u32) << 16 | i as u32, sel);
            }
        }
        self.selects = Rc::new(s);
    }
}

impl TextureSource for TexMgr {
    fn phase_buf(&self, phase: usize, i: usize) -> Option<usize> {
        let b = self.m.phase_buf(phase, i);
        (b < self.m.buffers.len()).then_some(b)
    }

    fn load(&mut self, assets: &Assets, buf: usize) -> Vec<[u32; 4]> {
        let Some(c) = self.m.load(buf).cloned() else { return vec![] };
        match self.m.gif(&c, assets) {
            Some(q) => q,
            None => {
                self.bad_chains += 1;
                vec![]
            }
        }
    }

    fn signal(&mut self, assets: &Assets, buf: usize) {
        match self.m.update_selects(buf) {
            Ok(()) => self.refresh(assets, buf),
            Err(r) => self.refused.push(("signal", buf, r)),
        }
    }

    fn selects(&self) -> Option<Rc<Selects>> {
        Some(self.selects.clone())
    }

    fn setup_set(&mut self, buf: usize, slot: u8) {
        let p = self.m.params;
        let (s, e) = match slot {
            0 => (0.0, p[0]),
            1 => (p[0], p[1]),
            _ => (p[1], 1.0),
        };
        self.m.setup(buf, s, e);
    }

    fn texmgr(&mut self) -> Option<&mut TexManager> {
        Some(&mut self.m)
    }

    fn frame_alpha(&mut self, _assets: &Assets, buf: usize, list: &[pkt::frame::AlphaTex]) {
        let m = &self.m;
        let tid = |id: u32| m.texture((id >> 16) as usize, (id & 0xFFFF) as usize);
        let mut all = vec![];
        for a in list {
            let own: Vec<usize> = a.textures.iter().filter_map(|&i| tid(i)).collect();
            all.extend(if a.searched { m.with_mip_levels(&own) } else { own });
            all.extend(a.material.and_then(tid));
        }
        let (t, p) = self.m.dyn_list(&all);
        self.m.set_dyn_list(buf, &t, &p);
        if let Some(lm) = self.m.light_map {
            self.m.add_dyn_tex(buf, lm);
        }
        // the pipe's overlay, the world's decal textures, the particles' textures
        if let Some(o) = self.m.overlay {
            self.m.add_dyn_tex(buf, o);
        }
        let decals = self.m.decals.clone();
        self.m.add_tex_list(buf, &decals, true);
        let particles = self.m.particles.clone();
        self.m.add_tex_list(buf, &particles, true);
    }
}
