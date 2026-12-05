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
    /// (lane n37) the pickups the frame's update took (`Wep PU`, `Wep Ammo PU`), in order
    pub pickups: Vec<net::app::Msg>,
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
/// (`w<index + 1>`) by PickVariant are its frame's `draws`; (lane n44) and Tick_0's blink clock (`CZSealBody::Tick_0`),
/// the body's since lane n40 -- left out, every blink went through the check as "a draw the record does not make"
/// (ctc4's joiner from 1242: 18 of them; its host's 9 never checked at all).
///
/// (lane n29) And the frame the object is gone at: rt_udp's silence over the record's own clock (`ui::netclock::silence`)
/// closes the connection in an update, the remote client leaves there (`net::recv::Receiver::client_leaves`:
/// NetClientLeaves frees its objects -- the SEAL's deletion callback, RemoteSealDeletionCallback); the first frame
/// after is the first that finds it gone (ctc4/1: 16856's update, frame 3638 -- the record's `[sn]` lines' SEAL
/// 4294967295 from there). None from that frame on.
///
/// (lane n41) And the game object a client received (class 4, the session master's), whole as each update left it,
/// numbered by the frame that reads it -- the update's `time net` prints before its frame's `[sim] F` line, so an update
/// before `[sim] F k` is frame k's: RemoteGameUpdateCallback's input (`NetGame::client_take`), as the live harness's
/// `GameSink` hands it. Without it the record path's client never learnt aiteam_00 / aiteam_08 (RefreshTeamValves
/// returns at once on a client) and every script test of aiteam_08 was refused (ckl1's joiner: 1,537 frame-anims).
///
/// (lane n41) With it the Hits each update handed HitPacketHandler (the shooter's reports: this side's damage, flinch
/// and death), numbered the same way -- the live harness's `HitSink` numbering, so `lan_hits` takes them as it does
/// the harness's. Without them the record path's player was never hit (ckl1's joiner: alive through its death at 1157).
pub(crate) type RecGame = Vec<(usize, Vec<u8>)>;
pub(crate) type RecHits = Vec<(usize, Vec<net::app::Msg>)>;

pub(crate) fn record_objects(log: &str, key: net::crypt::KeyPair, index: u16, callers: &std::collections::HashMap<String, String>) -> (Vec<Option<RecObj>>, Option<usize>, RecGame, RecHits) {
    use net::recv::Event;
    let leaves = ui::netclock::silence(log, Some(&key)).map(|s| s.leaves()).unwrap_or_default();
    let mut feed = net::recv::Feed::new(key);
    feed.leaves = leaves;
    let mut gone = None;
    let mut out: Vec<Option<RecObj>> = vec![];
    let (mut fields, mut blends, mut pickups) = (vec![], vec![], vec![]);
    let (mut draws, mut state) = (vec![], None::<u64>);
    let who = format!("w{}", index as u32 + 1);
    let pd = format!("[ai] {index} Pd ");
    let mut pose = None;
    let mut lod = None;
    let id = index.to_string();
    let mut major = 0u8;
    let s_line = format!("[sim] S {index} ");
    let mut game: RecGame = vec![];
    let mut hits: RecHits = vec![];
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[rand] ") {
            if let Some(h) = r.strip_prefix("state ") {
                state = u64::from_str_radix(h.trim(), 16).ok();
            } else {
                let w: Vec<&str> = r.split(' ').collect();
                let st = state.take();
                let pick = w.first().and_then(|a| callers.get(*a)).is_some_and(|f| f.starts_with("CAnimTypeRec::PickVariant") || f.starts_with("CZSealBody::Tick_0"));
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
            if let Some((f, evs)) = feed.line(line) {
                let game_now = evs.iter().any(|e| matches!(e, Event::Update { index: i, .. } if feed.rx.objects.get(i).is_some_and(|o| o.class == 4)));
                if game_now
                    && let Some(o) = feed.rx.objects.values().find(|o| o.class == 4)
                {
                    game.push((out.len(), o.data.clone()));
                }
                for e in evs {
                    match e {
                        Event::Master { .. } | Event::ClientLeaves { .. } => eprintln!("[n29] the record's update {f}: {e:?}"),
                        Event::Free { index: i } if i == index => {
                            eprintln!("[n29] the record's update {f}: the remote SEAL {index} freed (frame {} finds it gone)", out.len());
                            gone.get_or_insert(out.len());
                        }
                        Event::Update { index: i, field, .. } if i == index => fields.push(field),
                        Event::Msg(net::app::Msg::PushBlend(m)) if major == 3 && m.m_0 == index => blends.push(m),
                        Event::Msg(m @ (net::app::Msg::WepPu(_) | net::app::Msg::WepAmmoPu(_))) => pickups.push(m),
                        Event::Msg(m @ net::app::Msg::Hit(_)) => match hits.last_mut() {
                            Some((k, v)) if *k == out.len() => v.push(m),
                            _ => hits.push((out.len(), vec![m])),
                        },
                        _ => {}
                    }
                }
            }
        } else if line.starts_with("[sim] F ") {
            out.push(None);
        } else if line.starts_with(&s_line)
            && let (Some(slot), Some(o)) = (out.last_mut(), feed.rx.objects.get(&index))
        {
            *slot = Some(RecObj { fields: std::mem::take(&mut fields), blends: std::mem::take(&mut blends), obj: o.data.clone(), now: feed.rx.now, draws: std::mem::take(&mut draws), pose: pose.take(), lod: lod.take(), pickups: std::mem::take(&mut pickups) });
        }
    }
    (out, gone, game, hits)
}

/// (lane n26) The LAN round's remote SEAL in the scene: its body, the record's objects by frame or the live harness's
/// source (by tick), its object index and the local SEAL's record id, and the body's x z distance from the record's S
/// line at each frame's start (the comparison).
pub(crate) struct Live {
    pub body: Body,
    pub objs: Vec<Option<RecObj>>,
    /// (lane n29) the frame the record's object is gone at (`record_objects`: its client left, the object freed)
    pub gone: Option<usize>,
    /// (lane n29) by tick: the object and net time, and whether it is gone (the harness's receiving half freed it)
    pub vlan: Option<Box<dyn FnMut(usize, bool) -> (Option<(Vec<u8>, u32, Vec<i32>)>, bool)>>,
    pub idx: u16,
    pub pid: u32,
    pub off: Vec<f32>,
    /// (lane n37) respawned in the pause between rounds (`lan_respawn_remote`, after the frame's tick): the next frame's
    /// start has no record line -- the S line before it is the pause's start, the dead body -- so that frame is not
    /// measured (`off_skipped` names it). Measured, it read as the respawn's jump (ckl1: joiner 2120 665.5, host 2121 8.75).
    pub respawned: bool,
    /// the frame each `off` was measured at
    pub off_at: Vec<usize>,
    pub off_skipped: Vec<usize>,
    /// (lane n33) the frame its health bytes killed it (SetHealth's OnDeath: RefreshTeamValves counts it no more)
    pub died: Option<usize>,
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
    /// (lane n40) UpdateLODFlags' m_blink_eyes on it this frame (with `lod`), and its CBlink's first wait (the making's
    /// draw: `Scene::remote_blink_wait`) -- Tick_0's blink clock, run while the eyes are on (ckl1's joiner 1242: the
    /// remote's first blink, the host's SEAL by the corpse)
    pub blink_eyes: Option<bool>,
    pub blink_made: Option<f32>,
    /// frames ticked with UpdateLODFlags' flags, frames with them refused or absent
    pub lod_frames: (usize, usize),
    /// the flags given against the record's: frames compared, equal, the first difference
    pub lod_rec: (usize, usize, Option<String>),
    /// (lane n29) the frame its object was found gone at (NetClientLeaves -> RemoteSealDeletionCallback): the body is
    /// ticked no more. CZSealBody::Destroy on it is step 3's: until then it stands as its last tick left it.
    pub gone: Option<usize>,
    /// (lane n35) the object as the last frame took it (RemoteRespawn's ReCreate makes the SEAL over from it)
    pub last_obj: Option<Vec<u8>>,
    /// (lane n37) the frame's record pose lines, held from [`Body::tick_pre`] to [`Body::tick_rest`] (Some: a PreTick ran)
    pub pending_pose: Option<Option<std::collections::BTreeMap<i32, PartBits>>>,
    /// (lane n43) its place as the frame began, before CRemoteCtrl::PreTick's ease: the m_posW UpdateTargetList left for
    /// the online CollidePlayers' m_distSq (`tick_rest`). Measured after the ease, the distance parted from the game's at
    /// the first contact and ctc4's joiner pushed the remote off a wall a frame early (1458: 0.467).
    pub start_pos: Option<[f32; 3]>,
}

impl Body {
    /// One frame of the remote SEAL, its PreTick half: made on the object's first state (CreateRemoteSeal, its fields),
    /// else the frame's field updates and Push Blends taken up, then CRemoteCtrl::PreTick's ease (the frame's net time)
    /// and the body's PreTick -- at the entities' PreTick (1.0), before the frame's scripts (lane n37: a remote's first
    /// PreTick draws). [`Body::tick_rest`] runs its Tick after the local SEAL's. `rand`: the game's one stream (the
    /// mission's), drawn from where no record's draws are queued.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn tick_pre(
        &mut self,
        files: &mut gamez::files::Files,
        ovl: &overlay::Overlays,
        assets: &mut gamez::world::Assets,
        world: &gamez::world::World,
        db: &str,
        index: u16,
        o: &RecObj,
        dt: f32,
        rand: Option<&mut client::particles::Rand>,
    ) {
        self.pending_pose = None;
        if self.refused.is_some() {
            return;
        }
        self.last_obj = Some(o.obj.clone());
        let r = (|| -> Result<(), String> {
            if self.remote.is_none() {
                self.remote = Some(lan::seal::Remote::make(files, ovl, assets, world, db, index, &o.obj).map_err(|e| format!("CreateRemoteSeal: {e}"))?);
                match self.blink_made {
                    Some(t) => self.remote.as_mut().unwrap().player.blink = Some(sim::pose::Blink::new(t)),
                    None => eprintln!("[n40] the remote SEAL's CBlink wait not found in the record's making: its blinks not drawn"),
                }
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
            // (lane n42) with the game's one stream given they are drawn from it, the record's only checked: the remote's
            // PickVariant draws are the mission stream's (ctc4's joiner: its three picks at frame 0 come before the scripts'
            // WAIT -- re-seeded on a stream of its own they moved nothing, and firey_flames' wait took the picks' draw)
            if !o.draws.is_empty() || self.stream.is_some() {
                let st = self.stream.get_or_insert_with(Default::default).clone();
                st.borrow_mut().queue.extend(o.draws.iter().copied());
                st.borrow_mut().check_only = rand.is_some();
                r.player.stream = Some(st);
            }
            let e = self.ease.take(o.now, dt);
            if let Some(rf) = o.lod {
                let ours = self.lod.map(|(i, l, rc)| (i as u8) << 1 | (l as u8) << 2 | (rc as u8) << 3);
                let same = ours == Some(rf & 0xE);
                self.lod_rec.0 += 1;
                self.lod_rec.1 += same as usize;
                if !same {
                    self.lod_rec.2.get_or_insert(format!("frame {}: ours {ours:?} the record's {rf} (interp/lean/recoil {})", self.frames, rf & 0xE));
                }
            }
            if let (Some(e), Some(b)) = (self.blink_eyes.take(), r.player.blink.as_mut()) {
                b.eyes = e;
            }
            match self.lod.take() {
                Some((interp, lean, recoil)) => {
                    r.player.set_lod(interp, lean, recoil);
                    self.lod_frames.0 += 1;
                }
                None => self.lod_frames.1 += 1,
            }
            self.start_pos = Some(r.player.pos);
            let shared = Self::shares(&self.stream).then_some(rand).flatten();
            Self::drawn(r, shared, |r| r.frame_pre(world, assets, &o.obj, e, dt))
        })();
        match r {
            Ok(()) => self.pending_pose = Some(o.pose.clone()),
            Err(e) => {
                eprintln!("[n25] the remote SEAL's body refused after {} frames: {e} -- its place from the record's S line from here", self.frames);
                self.refused = Some(e);
            }
        }
    }

    /// (lane n42) The remote draws on the game's one stream: no record's draws queued, or queued only to be checked.
    fn shares(stream: &Option<std::rc::Rc<std::cell::RefCell<sim::machine::Stream>>>) -> bool {
        stream.as_ref().is_none_or(|s| s.borrow().check_only)
    }

    /// (lane n37) `f` on the remote with its PickVariant drawing the game's one stream `g` (when given): the stream in,
    /// then out with its draws counted.
    fn drawn<T>(r: &mut lan::seal::Remote, g: Option<&mut client::particles::Rand>, f: impl FnOnce(&mut lan::seal::Remote) -> Result<T, String>) -> Result<T, String> {
        let Some(g) = g else { return f(r) };
        r.player.rand = sim::ai::Lcg(g.state);
        let out = f(r);
        let mut n = 0u64;
        let mut x = sim::ai::Lcg(g.state);
        while x.0 != r.player.rand.0 && n < 4096 {
            x.rand();
            n += 1;
        }
        g.state = r.player.rand.0;
        g.draws += n;
        out
    }

    /// The remote SEAL's Tick half (after the local SEAL's Tick): its online CollidePlayers target the local SEAL
    /// (`local`: its id, its node's place as the last frame ended, its state and weapon weight after its own Tick this
    /// frame), then the body's Tick and post ticks; its parts checked against the record's pose lines.
    pub(crate) fn tick_rest(&mut self, world: &gamez::world::World, assets: &gamez::world::Assets, local: Option<(u32, [f32; 3], i32, f32)>, rand: Option<&mut client::particles::Rand>) {
        let Some(pose) = self.pending_pose.take() else { return };
        if self.refused.is_some() {
            return;
        }
        let r = (|| -> Result<(), String> {
            let r = self.remote.as_mut().ok_or("no remote SEAL")?;
            let me = self.start_pos.take().unwrap_or(r.player.pos);
            r.player.online = local.map(|(id, pos, state, weight)| {
                let d = [pos[0] - me[0], pos[1] - me[1], pos[2] - me[2]];
                let other = sim::players::Other { active: true, state, weight, pos, ai: false, carries_me: false, carried_by_me: false };
                sim::play::OnlineTargets {
                    targets: vec![sim::players::Target { id, ty: 2, dist_sq: d[0] * d[0] + d[1] * d[1] + d[2] * d[2], seal: Some(other) }],
                    check: true,
                    meet: 0.65,
                }
            });
            let shared = Self::shares(&self.stream).then_some(rand).flatten();
            Self::drawn(r, shared, |r| r.frame_rest(world, assets))?;
            if let Some(rp) = pose.as_ref() {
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

/// (lane n29) The online game's valves as a LAN round's mission starts, for the mission's ZAnim (its `objectives` reads
/// `player_team`, `mp_timer`, the scores): the valves CZNetGame's Initialize makes or finds (fts_mission.cpp:3998-4040:
/// `mp_major_game_state` .. `terrs_team_score`) and those its UpdateLocalGame reads, each at the record's front end's
/// last value (its `[fe] V` lines: the port traces each change the menus make, none once the mission runs -- the
/// front end this side does not run, as the pad comes from the record), then the online mission's start
/// (`func_002A6C50`, OnMissionStart): `mp_timer` 1 (CValve::Create's three-argument form sets it), `mp_game_over` 0,
/// `mp_half_rounds` (mp_max_rounds + 1) / 2, the hostages 0, `mp_penalty` and `total_mp_kills` 0, `mp_score00` /
/// `mp_score08` the game's `m_120` / `m_124` and `mp_game_type` its type (the host's GameState object as the joiner
/// holds it at the mission's first frame: RemoteGameUpdateCallback's `m_1f`, `m_20`, the flags' `m_b8`; on the host its
/// own object, lane n35), `mp_winner`
/// 64. The team valves are RefreshTeamValves' (`set_lan_teams`), not carried. NOT run: the round's clock (`m_max_game_time`
/// = mp_max_round_time s; at 0 the master sets mp_timer 0, fts_mission.cpp:4741) -- a round past it is not this.
///
/// (lane n35) And whether this side is the round's client (the game object received, not its own): there the team valves
/// `aiteam_00` / `aiteam_08` are the object's (RemoteGameUpdateCallback: the flags' `m_b17` / `m_b21`), RefreshTeamValves
/// counting nothing.
pub(crate) fn online_valves(log: &str, key: net::crypt::KeyPair) -> Result<(Vec<ui::exec::Valve>, bool), String> {
    const NAMES: [&str; 32] = [
        "mp_major_game_state", "mp_minor_game_state", "mp_join_game", "player_team", "late_joiner", "mp_45_sec_clock",
        "mp_x_sec_clock", "mp_prog_timer1", "mp_penalty", "player_join_count", "player_ready_count", "mp_persistent",
        "mp_bomb", "mp_game_over", "bomb_owner", "mp_round_count", "mp_team_unbalance", "mp_teams_too_big", "mp_spectator",
        "skip_effects", "mp_half_rounds", "total_mp_kills", "mp_allow_respawn", "mp_max_rounds", "mp_max_round_time",
        "seals_team_score", "terrs_team_score", "mp_friendly_fire", "EQlimit", "mp_locked_game", "mp_hostages_by_seals",
        "mp_hostages_by_turds",
    ];
    let mut last: std::collections::BTreeMap<&str, i64> = Default::default();
    let mut feed = net::recv::Feed::new(key);
    let mut game = None;
    let mut own: Option<Vec<u8>> = None;
    let mut client = false;
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[fe] V ") {
            let (n, v) = r.rsplit_once(' ').ok_or("a `[fe] V` line without a value")?;
            if let (Some(k), Ok(v)) = (NAMES.iter().find(|k| **k == n), v.trim().parse::<i64>()) {
                last.insert(k, v);
            }
        } else if line.starts_with("[net] ") {
            feed.line(line);
            // (lane n35) the session master's own game object (index 0, ftsNetworkGameInit's: made zeroed, then its
            // field updates) -- the host holds no received one
            if let Some(net::record::Event::FieldOut { index: 0, class: 4, pairs, .. }) = net::record::event(line) {
                let d = own.get_or_insert_with(|| vec![0u8; 92]);
                let mut i = 0;
                while i < pairs.len() {
                    let r = net::recv::field_range(4, pairs[i]).ok_or("the host's game object: a field the schema lacks")?;
                    let n = r.len();
                    d.get_mut(r).ok_or("the host's game object: a field past its end")?.copy_from_slice(pairs.get(i + 1..i + 1 + n).ok_or("the host's game object: a field update cut short")?);
                    i += 1 + n;
                }
            }
        } else if line.starts_with("[sim] F ") {
            let rx = feed.rx.objects.values().find(|o| o.class == 4).map(|o| o.data.clone());
            client = rx.is_some();
            game = rx.or(own).map(|d| ui::lan::session::GameObject::from_bytes(&d));
            break;
        }
    }
    let game = game.ok_or("no GameState object held at the mission's first frame")?;
    for k in ["player_team", "mp_max_rounds", "mp_max_round_time"] {
        if !last.contains_key(k) {
            return Err(format!("the record's front end never set `{k}`"));
        }
    }
    last.insert("mp_timer", 1);
    last.insert("mp_game_over", 0);
    last.insert("mp_half_rounds", (last["mp_max_rounds"] + 1) / 2);
    last.insert("mp_hostages_by_seals", 0);
    last.insert("mp_hostages_by_turds", 0);
    last.insert("mp_penalty", 0);
    last.insert("total_mp_kills", 0);
    last.insert("mp_score00", game.m_1f as i64);
    last.insert("mp_score08", game.m_20 as i64);
    last.insert("mp_winner", 64);
    last.insert("mp_game_type", game.bits(8, 3) as i64);
    if client {
        last.insert("aiteam_00", game.bits(17, 4) as i64);
        last.insert("aiteam_08", game.bits(21, 4) as i64);
    }
    Ok((last.into_iter().map(|(n, v)| ui::exec::Valve { name: n.as_bytes().to_vec(), value: v as u16, ty: 1 }).collect(), client))
}
