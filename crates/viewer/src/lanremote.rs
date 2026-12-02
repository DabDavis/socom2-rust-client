//! (lane n25) A LAN round's remote SEAL as the receiving game has it: `lan::seal::Remote` (CreateRemoteSeal under a
//! CRemoteCtrl, its body ticked by `sim::play::Player`: lanes n4/n5, held whole to the records' `[sim] S` lines by
//! `lan`'s tests/seal.rs) made on the SEAL object's first state and ticked each frame AFTER the player (the entities'
//! order: the local SEAL is made first), from the object as the frame's zNetUpdate left it. Its body -- place, state,
//! quaternion, m_velW, the posed parts (the neck the player's sensor ray aims at) -- is what the player's online
//! CollidePlayers, the target lists and the sensing read at the next frame's start.
//!
//! The object comes from the record's own `[net]` lines (`record_objects`: `net::recv::Feed`, each field update and
//! Push Blend in order, the object at the remote SEAL's `[sim] S` line) or, with `--vlan`, from the live harness's
//! receiving half (every field taken up each frame: `Remote::field(-1)` -- the same while no round restarts).
//! PickVariant's draws are the body's own stream (`Player::rand`): the LAN records trace no rand state.

pub(crate) struct RecObj {
    /// the field updates the frame's zNetUpdate handed the remote SEAL (IncrementalUpdateRemoteSeal), in order
    pub fields: Vec<i32>,
    /// the Push Blends it handed (PushBlendAnimPacketHandler), in play
    pub blends: Vec<net::app::PushBlend>,
    /// the object as the frame's update left it, and DME's net time then
    pub obj: Vec<u8>,
    pub now: u32,
}

/// The remote SEAL object `index`'s state for each frame of the record (by `[sim] F` line: the frame's object at the
/// SEAL's `[sim] S` line; None before the object is made).
pub(crate) fn record_objects(log: &str, key: net::crypt::KeyPair, index: u16) -> Vec<Option<RecObj>> {
    use net::recv::Event;
    let mut feed = net::recv::Feed::new(key);
    let mut out: Vec<Option<RecObj>> = vec![];
    let (mut fields, mut blends) = (vec![], vec![]);
    let mut major = 0u8;
    let s_line = format!("[sim] S {index} ");
    for line in log.lines() {
        if line.starts_with("[net] ") {
            if let Some(m) = line.split(" state major ").nth(1).and_then(|r| r.split(' ').next()).and_then(|x| x.parse::<u8>().ok()) {
                major = m;
            }
            if let Some((_, evs)) = feed.line(line) {
                for e in evs {
                    match e {
                        Event::Update { index: i, field, .. } if i == index => fields.push(field),
                        Event::Msg(net::app::Msg::PushBlend(m)) if major == 3 && m.m_0 == index => blends.push(m),
                        _ => {}
                    }
                }
            }
        } else if line.starts_with("[sim] F ") {
            out.push(None);
        } else if line.starts_with(&s_line)
            && let (Some(slot), Some(o)) = (out.last_mut(), feed.rx.objects.get(&index))
        {
            *slot = Some(RecObj { fields: std::mem::take(&mut fields), blends: std::mem::take(&mut blends), obj: o.data.clone(), now: feed.rx.now });
        }
    }
    out
}

/// (lane n26) The LAN round's remote SEAL in the scene: its body, the record's objects by frame or the live harness's
/// source (by tick), its object index and the local SEAL's record id, and the body's x z distance from the record's S
/// line at each frame's start (the comparison).
pub(crate) struct Live {
    pub body: Body,
    pub objs: Vec<Option<RecObj>>,
    pub vlan: Option<Box<dyn FnMut(usize) -> Option<(Vec<u8>, u32)>>>,
    pub idx: u16,
    pub pid: u32,
    pub off: Vec<f32>,
}

/// The remote SEAL's body in the viewer.
#[derive(Default)]
pub(crate) struct Body {
    pub remote: Option<lan::seal::Remote>,
    ease: lan::remote::Ease,
    /// the first refusal (the body stops there; the caller falls back, said)
    pub refused: Option<String>,
    pub frames: usize,
}

impl Body {
    /// One frame of the remote SEAL: made on the object's first state (CreateRemoteSeal, its fields), else the frame's
    /// field updates and Push Blends taken up, then CRemoteCtrl::PreTick's ease (the frame's net time) and the body's
    /// tick with the local SEAL in its online CollidePlayers targets (`local`: its id, its node's place as the last
    /// frame ended, its state and weapon weight after its own Tick this frame).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn tick(
        &mut self,
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
        assets: &mut gamez::world::Assets,
        world: &gamez::world::World,
        db: &str,
        index: u16,
        o: &RecObj,
        dt: f32,
        local: Option<(u32, [f32; 3], i32, f32)>,
    ) {
        if self.refused.is_some() {
            return;
        }
        let r = (|| -> Result<(), String> {
            if self.remote.is_none() {
                self.remote = Some(lan::seal::Remote::make(files, ovl, assets, world, db, index, &o.obj).map_err(|e| format!("CreateRemoteSeal: {e}"))?);
            } else {
                let r = self.remote.as_mut().unwrap();
                for &f in &o.fields {
                    r.field(f, &o.obj).map_err(|e| format!("field {f}: {e}"))?;
                }
                for m in &o.blends {
                    r.push_blend(m, None).map_err(|e| format!("Push Blend kind {}: {e}", m.m_4))?;
                }
            }
            let r = self.remote.as_mut().unwrap();
            let e = self.ease.take(o.now, dt);
            r.player.online = local.map(|(id, pos, state, weight)| {
                let me = r.player.pos;
                let d = [pos[0] - me[0], pos[1] - me[1], pos[2] - me[2]];
                let other = sim::players::Other { active: true, state, weight, pos, ai: false, carries_me: false, carried_by_me: false };
                sim::play::OnlineTargets {
                    targets: vec![sim::players::Target { id, ty: 2, dist_sq: d[0] * d[0] + d[1] * d[1] + d[2] * d[2], seal: Some(other) }],
                    check: true,
                    meet: 0.65,
                }
            });
            r.frame(world, assets, &o.obj, e, dt)?;
            Ok(())
        })();
        match r {
            Ok(()) => self.frames += 1,
            Err(e) => {
                eprintln!("[n25] the remote SEAL's body refused after {} frames: {e} -- its place from the record's S line from here", self.frames);
                self.refused = Some(e);
            }
        }
    }

    /// Where the body stands now (place, state, quaternion, m_velW), None before it is made or once refused.
    pub(crate) fn now(&self) -> Option<([f32; 3], i32, [f32; 4], [f32; 3])> {
        let p = &self.remote.as_ref().filter(|_| self.refused.is_none())?.player;
        Some((p.pos, p.body.stack.state as i32, p.quat.0, p.vel_w))
    }

    /// (lane n25) Its weapon weight (`m_wep_seq.Weight()`: what a CollidePlayers target reads), None before it is made.
    pub(crate) fn weight(&mut self) -> Option<f32> {
        if self.refused.is_some() {
            return None;
        }
        let p = &mut self.remote.as_mut()?.player;
        Some(p.body.wep_weight().unwrap_or(p.body.wep_w))
    }

    /// (lane n26) Its body as a walk meets it (the camera's CheckDIShoot ray: GetIntersects' characters): the made SEAL's
    /// tree posed by its parts at its place (`sim::aipose::char_node`), the PERSON material's index `person`.
    pub(crate) fn node(&self, person: Option<usize>) -> Option<gamez::node::Node> {
        let r = self.remote.as_ref().filter(|_| self.refused.is_none())?;
        let p = &r.player;
        sim::aipose::char_node(&r.made, &p.ps.parts, p.quat.0, p.pos, person?, crate::collide::held_node(&p.body.kit), &[]).ok()
    }

    /// Its posed parts (the neck's), with `now`.
    pub(crate) fn parts(&self) -> Option<&sim::pose::Parts> {
        Some(&self.remote.as_ref().filter(|_| self.refused.is_none())?.player.ps.parts)
    }
}
