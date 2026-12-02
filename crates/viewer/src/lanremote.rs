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
    /// (lane n27) the console's rand() draws this SEAL's tick made in the frame, PickVariant's (a record made with
    /// PLAT_RAND_TRACE=2 PLAT_RAND_STATE=1 and its `callers.txt`: each the stream's state before it and the draw)
    pub draws: Vec<(u64, i32)>,
    /// (lane n27) the remote's parts after its tick as the record poses them (`[ai] <index> Pd`: PLAT_POSE_TRACE=2), by
    /// part id: position, rotation, node translation (bits; None where the line prints `-`)
    pub pose: Option<std::collections::BTreeMap<i32, PartBits>>,
    /// (lane n27) the camera SEAL's UpdateLODFlags on it this frame as the record's `[sn] D` line has it (the flags after)
    pub lod: Option<u8>,
}

/// (lane n27) A part as a pose line prints it.
pub(crate) type PartBits = ([u32; 3], [u32; 4], Option<[u32; 3]>);

/// A `[ai] <id> Pd` line's parts: `p <id>[@slot][^parent] <active> <pos 3> <rot 4> <saved 3> <saved 4> <node t 3 | - - ->`.
fn pose_parts(line: &str) -> Option<std::collections::BTreeMap<i32, PartBits>> {
    let t: Vec<&str> = line.split_whitespace().collect();
    let mut k = t.iter().position(|x| *x == "p")?;
    let mut out = std::collections::BTreeMap::new();
    let h = |x: &str| sim::record::hexf(x).map(f32::to_bits);
    while t.get(k) == Some(&"p") {
        let id: i32 = t.get(k + 1)?.split(['@', '^']).next()?.parse().ok()?;
        let v = t.get(k + 3..k + 20)?;
        let pos = [h(v[0])?, h(v[1])?, h(v[2])?];
        let rot = [h(v[3])?, h(v[4])?, h(v[5])?, h(v[6])?];
        let nt = (|| Some([h(v[14])?, h(v[15])?, h(v[16])?]))();
        out.insert(id, (pos, rot, nt));
        k += 20;
    }
    Some(out)
}

/// The remote SEAL object `index`'s state for each frame of the record (by `[sim] F` line: the frame's object at the
/// SEAL's `[sim] S` line; None before the object is made).
///
/// (lane n27) `callers`: the record's `callers.txt` (each draw's ra0 named): the draws the remote SEAL's tick made
/// (`w<index + 1>`) by PickVariant are its frame's `draws`; another caller's (the blink clock: Tick_0's, the LOD's) are
/// not this body's to make.
pub(crate) fn record_objects(log: &str, key: net::crypt::KeyPair, index: u16, callers: &std::collections::HashMap<String, String>) -> Vec<Option<RecObj>> {
    use net::recv::Event;
    let mut feed = net::recv::Feed::new(key);
    let mut out: Vec<Option<RecObj>> = vec![];
    let (mut fields, mut blends) = (vec![], vec![]);
    let (mut draws, mut state) = (vec![], None::<u64>);
    let who = format!("w{}", index as u32 + 1);
    let pd = format!("[ai] {index} Pd ");
    let mut pose = None;
    let mut lod = None;
    let id = index.to_string();
    let mut major = 0u8;
    let s_line = format!("[sim] S {index} ");
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[rand] ") {
            if let Some(h) = r.strip_prefix("state ") {
                state = u64::from_str_radix(h.trim(), 16).ok();
            } else {
                let w: Vec<&str> = r.split(' ').collect();
                let st = state.take();
                let pick = w.first().and_then(|a| callers.get(*a)).is_some_and(|f| f.starts_with("CAnimTypeRec::PickVariant"));
                if let (true, Some(st), Some(v)) = (pick && w.get(3) == Some(&who.as_str()), st, w.get(4).and_then(|x| x.parse::<i32>().ok())) {
                    draws.push((st, v));
                }
            }
            continue;
        }
        // `[sn] D <me> ... | <id> <distSq> <ai> <awake> <rendered> <before> <after> ... own ..`
        if let Some(r) = line.strip_prefix("[sn] D ") {
            let t: Vec<&str> = r.split_whitespace().collect();
            lod = t.iter().position(|x| *x == "|").and_then(|b| {
                let k = b + 1 + t[b + 1..].iter().position(|x| *x == id)?;
                t.get(k + 6)?.parse::<u8>().ok()
            });
            continue;
        }
        if line.starts_with(&pd) {
            pose = pose_parts(line);
            // the Pd line follows the S line's frame: hand it to the frame's object
            if let Some(Some(o)) = out.last_mut() {
                o.pose = pose.take();
            }
            continue;
        }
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
            *slot = Some(RecObj { fields: std::mem::take(&mut fields), blends: std::mem::take(&mut blends), obj: o.data.clone(), now: feed.rx.now, draws: std::mem::take(&mut draws), pose: pose.take(), lod: lod.take() });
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
    /// (lane n27) the record's draws for its PickVariant (`Player::stream`): made, equal to the record's, the first
    /// difference -- None without a record's rand state
    pub stream: Option<std::rc::Rc<std::cell::RefCell<sim::machine::Stream>>>,
    pub draws: (usize, usize, Option<String>),
    /// (lane n27) the parts against the record's pose lines: frames compared, frames whole, (part, what) counts, first
    pub pose: (usize, usize, std::collections::BTreeMap<(i32, &'static str), usize>, Option<String>),
    /// (lane n27) its world child (`client::seals::place`: the render stamps its node -- the player's UpdateLODFlags
    /// reads that), posed each frame from its parts; None before it is made
    pub child: Option<usize>,
    /// (lane n27) the flags the camera SEAL's UpdateLODFlags wrote on it this frame (interpolate, lean, recoil: the
    /// player's PreTick, before this body's tick), taken at the tick; None: not computed this frame (its own stand)
    pub lod: Option<(bool, bool, bool)>,
    /// frames ticked with UpdateLODFlags' flags, frames with them refused or absent
    pub lod_frames: (usize, usize),
    /// the flags given against the record's: frames compared, equal, the first difference
    pub lod_rec: (usize, usize, Option<String>),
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
                // (lane n28) what it was made as: the object's character type and packed items (the other side's kit)
                eprintln!(
                    "[n28] the remote SEAL {index} made: type {:?}, items {:?}",
                    String::from_utf8_lossy(&lan::seal::char_name(&o.obj)),
                    lan::seal::unpack_weapons(&o.obj).iter().map(|w| w.0).collect::<Vec<_>>()
                );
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
            // (lane n27) the frame's draws on the body's stream (re-seeded to the record's state before each, checked)
            if !o.draws.is_empty() || self.stream.is_some() {
                let st = self.stream.get_or_insert_with(Default::default).clone();
                st.borrow_mut().queue.extend(o.draws.iter().copied());
                r.player.stream = Some(st);
            }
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
            if let Some(rf) = o.lod {
                let ours = self.lod.map(|(i, l, rc)| (i as u8) << 1 | (l as u8) << 2 | (rc as u8) << 3);
                let same = ours == Some(rf & 0xE);
                self.lod_rec.0 += 1;
                self.lod_rec.1 += same as usize;
                if !same {
                    self.lod_rec.2.get_or_insert(format!("frame {}: ours {ours:?} the record's {rf} (interp/lean/recoil {})", self.frames, rf & 0xE));
                }
            }
            match self.lod.take() {
                Some((interp, lean, recoil)) => {
                    r.player.set_lod(interp, lean, recoil);
                    self.lod_frames.0 += 1;
                }
                None => self.lod_frames.1 += 1,
            }
            r.frame(world, assets, &o.obj, e, dt)?;
            if let Some(rp) = o.pose.as_ref() {
                let mut whole = true;
                for (id, (pos, rot, nt)) in rp {
                    let Some(q) = r.player.ps.parts.part(*id as usize) else { continue };
                    let ours: PartBits = (q.pos.map(f32::to_bits), q.rot.map(f32::to_bits), q.node_t.map(|t| t.map(f32::to_bits)));
                    for (what, same) in [("pos", ours.0 == *pos), ("rot", ours.1 == *rot), ("node t", nt.is_none() || ours.2 == *nt)] {
                        if !same {
                            whole = false;
                            *self.pose.2.entry((*id, what)).or_default() += 1;
                            let top = r.player.body.stack.top().and_then(|t| t.anims.first()).map(|a| (a.frame, a.ffrac, a.tfrac));
                            self.pose.3.get_or_insert(format!("frame {}: part {id} {what} (our top anim's frame, ffrac, tfrac {top:?})", self.frames));
                        }
                    }
                }
                self.pose.0 += 1;
                self.pose.1 += whole as usize;
            }
            if let Some(st) = self.stream.as_ref() {
                let mut st = st.borrow_mut();
                if !st.queue.is_empty() && st.first_diff.is_none() {
                    st.first_diff = Some(format!("{} draws of the record not made", st.queue.len()));
                }
                st.queue.clear();
                self.draws.0 += std::mem::take(&mut st.made);
                self.draws.1 += std::mem::take(&mut st.same);
                if let Some(d) = st.first_diff.take() {
                    self.draws.2.get_or_insert(format!("frame {}: {d}", self.frames));
                }
            }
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
