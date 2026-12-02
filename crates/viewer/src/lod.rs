//! Lane aibody: CZSealBody::UpdateLODFlags live (seal.cpp, OVL2 0x552850: the camera SEAL's PreTick -- the
//! player's -- before every other SEAL's: the records' `[sn] D` line comes before the frame's first `a` line) over
//! the player's live target list (lane sense4's `tlist::Live`), `sim::tlist::update_lod_flags` (held by lane sense's
//! `lod_record`, 1,598/1,598 calls). Its inputs, each from this side:
//! - each target SEAL's `Rendered(2)`: whether either of the viewer's last TWO RenderWorlds stamped its node
//!   (CPipe::RenderMesh -> RenderVisual: active, its region seen, TestFOV not 2, a visual past its level of detail --
//!   `pkt::frame`'s `rendered` list). The stamp is zVid.frameNumber's, and CCoreState::Tick runs the scheduler, THEN
//!   zVid_Swap (frameNumber++), THEN RenderWorld: a render stamps the number the next tick reads, the render before
//!   it that number less 1 -- CNode::Rendered(2) takes both. (lane n27: read as "the last render" the LAN remote left
//!   the view a frame early, ctc4's 382, the camera turning away.) A last walk refused (its list partial), or no
//!   render since the last tick: the flags refused (not guessed);
//! - the list's members in its order and their m_distSq (the live list this frame: UpdateTargetList at PreTickAll
//!   is before the player's PreTick), AsSeal (the turrets left out);
//! - LodAiDriven / LodAiAwake: an AI SEAL's controller neither asleep (bit 8) nor dozing (bit 9) -- the walk's
//!   `Ctl::{asleep, snoozing}`;
//! - m_kit.IsZoomed() (IsUsingScope || IsUsingBinocs: the gate's scope or binoculars), data_003DF1B0 (the
//!   controllers' switch: `Play::ctrl_switch`), the limits data_0064FC70 / data_0064FC78 (OVL2's words);
//! - the flags before: the SEAL's as the last call left them; before any call the first frame's (all off: the
//!   creation's as `sim::aipose::first_frame` poses it, held on pw2a).
//!
//! The player's own flags (all on when its node is drawn) are left to `sim::play::Player` (`first_tick_done`).

use crate::Scene;

#[derive(Default)]
pub(crate) struct LodLive {
    /// each census SEAL's flags (blink | interp << 1 | lean << 2 | recoil << 3 | footsteps << 4)
    pub flags: std::collections::HashMap<usize, u8>,
    pub limits: Option<(i32, i32)>,
    /// the pipe's render count at the last call (a tick with no render between refuses)
    pub renders: Option<u64>,
    pub refused: Option<String>,
    pub calls: usize,
    /// target SEALs drawn / walked over all calls
    pub drawn: usize,
    pub walked: usize,
    /// negative control: calls whose flags differ with every target taken as not drawn
    pub ctl_differ: usize,
    /// (lane ai4) the player's own m_blink_eyes (set once its node was drawn)
    pub own_blink: bool,
    /// (lane n27) a LAN round's remote SEAL (a target past the census: `lanremote`) -- its flags this call, None when the
    /// call refused or the remote was not in the list
    pub remote: Option<u8>,
    /// (lane n27) the nodes the render before the last stamped (`Rendered(2)`'s `frameNumber - 1`), and the last's as
    /// the last call (or paused frame) took it
    pub before: std::collections::HashSet<Vec<u8>>,
    pub last: std::collections::HashSet<Vec<u8>>,
    /// the render count `last` is of
    pub last_at: u64,
}

impl Scene {
    /// (lane n27) The renders' stamps as `Rendered(2)` reads them: the last render's nodes and the one's before (a render
    /// whole: a refused walk's list is partial and refused where read). Called at each tick and each paused frame.
    pub(crate) fn lod_seen(&mut self) {
        let renders = self.pipe.renders;
        let l = &mut self.lod;
        if renders == l.last_at {
            return;
        }
        let now: std::collections::HashSet<Vec<u8>> = self.pipe.rendered.iter().cloned().collect();
        l.before = if renders == l.last_at + 1 { std::mem::replace(&mut l.last, now) } else {
            // more than one render since (not the ticks' rule: refused where read); the render before unknown
            l.last = now;
            Default::default()
        };
        l.last_at = renders;
    }

    /// UpdateLODFlags for this frame (the player's PreTick), after the target lists' update (`collide_seen`).
    pub(crate) fn lod_frame(&mut self, p: &crate::play::Play) {
        let r = self.lod_compute(p);
        let l = &mut self.lod;
        l.renders = Some(self.pipe.renders);
        if r.is_err() {
            l.remote = None;
        }
        match r {
            Ok(()) => {
                if let Some(e) = l.refused.take() {
                    eprintln!("[ab] UpdateLODFlags computed again (was refused: {e})");
                }
            }
            Err(e) => {
                if l.refused.as_deref() != Some(e.as_str()) {
                    eprintln!("[ab] UpdateLODFlags refused: {e}");
                }
                l.refused = Some(e);
            }
        }
    }

    fn lod_compute(&mut self, p: &crate::play::Play) -> Result<(), String> {
        if self.lod.limits.is_none() {
            let rd = |a: u32| self.ovl.zsealetc.at(a, 4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
            self.lod.limits = Some((rd(0x64FC70).ok_or("data_0064FC70")?, rd(0x64FC78).ok_or("data_0064FC78")?));
        }
        let (lean_limit, step_limit) = self.lod.limits.unwrap();
        // Rendered(2): the last render's stamps -- one render since the last tick, its walk whole
        let renders = self.pipe.renders;
        // no render yet: every node's stamp the constructor's 0 (zVid.frameNumber long past 1 by the load's frames):
        // none drawn
        if renders > 0 && self.lod.renders.is_some_and(|r| r + 1 != renders) {
            return Err(format!("{} renders since the last tick (the stamps' frame not this side's)", renders - self.lod.renders.unwrap()));
        }
        if renders > 0 && let Some(e) = &self.pipe.rendered_refused {
            return Err(format!("the last RenderWorld refused ({e}): its stamps partial"));
        }
        // Rendered(2): stamped by the last render or the one before (none before the first render)
        self.lod_seen();
        let drawn: std::collections::HashSet<&[u8]> =
            if renders == 0 { Default::default() } else { self.lod.last.iter().chain(&self.lod.before).map(|v| v.as_slice()).collect() };
        let f = self.mz.as_ref().and_then(|m| m.free.as_ref()).ok_or("no free walk")?;
        let live = self.tlive.as_ref().ok_or("the target lists not set up")?;
        let me = f.seals.iter().position(|s| s.player).ok_or("no player in the census")?;
        let list = live.list_of(me)?;
        let w = self.world.as_ref().ok_or("no world")?;
        let node_drawn = |child: Option<usize>| -> bool { child.and_then(|c| w.tree.children.get(c)).is_some_and(|n| drawn.contains(n.name.as_slice())) };
        let mut seals = vec![];
        let mut census = vec![];
        // (lane n27) a LAN round's remote SEAL: the target after the census (follow.rs's SealIn), its world child the
        // remote body's (`lanremote::Body::child`; before it is made, none: not drawn)
        let remote_child = self.lanr.as_ref().map(|l| l.body.child);
        for (id, d) in list {
            let Some(j) = live.census_of(id) else { continue };
            if j == f.seals.len()
                && let Some(c) = remote_child
            {
                seals.push(sim::tlist::LodSeal { id, dist_sq: d, ai: false, awake: true, rendered: node_drawn(c), flags: self.lod.flags.get(&j).copied().unwrap_or(0) });
                census.push(j);
                continue;
            }
            let s = f.seals.get(j).ok_or("a list member past the census")?;
            let ai = !s.player;
            let awake = match f.ctls.get(j).and_then(|k| k.as_ref()) {
                Some(k) => !(k.asleep || k.snoozing),
                None if ai => return Err(format!("{}: an AI SEAL with no controller (its sleep bits unknown)", String::from_utf8_lossy(&s.name))),
                None => true,
            };
            // its world child: the census's, else the follower body's
            let child = s.child.or_else(|| self.followers.iter().find(|x| x.idx == j).map(|x| x.play.child));
            seals.push(sim::tlist::LodSeal { id, dist_sq: d, ai, awake, rendered: node_drawn(child), flags: self.lod.flags.get(&j).copied().unwrap_or(0) });
            census.push(j);
        }
        let g = &p.player.gate;
        let inp = sim::tlist::LodIn { zoomed: g.scope || g.binocs, opt: p.ctrl_switch, lean_limit, step_limit, rendered: node_drawn(Some(p.child)), own: 0 };
        if inp.zoomed {
            for (s, &j) in seals.iter().zip(&census) {
                if !self.lod.flags.contains_key(&j) && s.dist_sq >= 625.0 * 100.0 && (s.rendered || !inp.opt) && !(s.ai && !s.awake) {
                    return Err("zoomed: a far SEAL's blink kept from before any call (the creation's word not known)".into());
                }
            }
        }
        let mut ctl = seals.clone();
        ctl.iter_mut().for_each(|s| s.rendered = false);
        let own = sim::tlist::update_lod_flags(&inp, &mut seals);
        sim::tlist::update_lod_flags(&inp, &mut ctl);
        let l = &mut self.lod;
        l.own_blink |= own & sim::tlist::LOD_BLINK != 0;
        l.calls += 1;
        l.walked += seals.len();
        l.drawn += seals.iter().filter(|s| s.rendered).count();
        l.ctl_differ += (ctl.iter().map(|s| s.flags).ne(seals.iter().map(|s| s.flags))) as usize;
        l.remote = None;
        for (s, j) in seals.iter().zip(census) {
            l.flags.insert(j, s.flags);
            if remote_child.is_some() && j == f.seals.len() {
                l.remote = Some(s.flags);
            }
        }
        Ok(())
    }

    /// A census SEAL's flags as `sim::aipose::Lod` (the last UpdateLODFlags'; before any, the first frame's).
    /// (lane aiframe1) UpdateLODFlags' m_animate_footsteps on this SEAL (`LOD_STEPS`); `None` never written by it (the
    /// body's own value stands)
    pub(crate) fn lod_steps(&self, census: usize) -> Option<bool> {
        self.lod.flags.get(&census).map(|f| f & sim::tlist::LOD_STEPS != 0)
    }

    pub(crate) fn lod_of(&self, census: usize) -> Result<sim::aipose::Lod, String> {
        if let Some(e) = &self.lod.refused {
            return Err(format!("UpdateLODFlags: {e}"));
        }
        let f = self.lod.flags.get(&census).copied().unwrap_or(0);
        Ok(sim::aipose::Lod {
            blink: f & sim::tlist::LOD_BLINK != 0,
            interpolate: f & sim::tlist::LOD_INTERP != 0,
            lean: f & sim::tlist::LOD_LEAN != 0,
            recoil: f & sim::tlist::LOD_RECOIL != 0,
        })
    }
}
