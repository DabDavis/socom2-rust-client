//! Lane ai9: the Navy SEALs following the player on `--mission --play`, their bodies ticked as the player's
//! (`sim::play::Player`: the CZSealBody tick is one class for the player and an AI) from their controllers'
//! throttles and stance (`client::mzfree`'s `follow_frame` over `sim::followai`) in place of the pad.

use crate::Scene;

/// (lane ai5) The parts of the scene a body's frame set-up writes ([`BodyCx`]), borrowed field by field: the world, the
/// mission and the followers stay free to borrow beside it.
macro_rules! body_cx {
    ($s:expr) => {
        BodyCx {
            ab: &mut $s.ab,
            tlive: $s.tlive.as_mut(),
            enemy_drive: &mut $s.enemy_drive,
            blink_made: &$s.blink_made,
            combat: $s.combat.as_ref(),
            tick_dt: $s.replay_dt.then_some($s.sn4_dt),
            asleep_dt: if $s.replay_dt { $s.sn4_dt } else { 1.0 / 60.0 },
            blood_textures: $s.blood_textures,
        }
    };
}

pub(crate) struct Follower {
    /// its place in the walk's census (`Free::seals`)
    pub idx: usize,
    pub name: String,
    pub play: crate::play::Play,
    pub refused: Option<String>,
    /// (lane aibody25) CAiSScript's m_78: the set its OnSignal(2) kept aside
    pub script_m78: Option<usize>,
    /// (lane aibody) an AI SEAL the follow does not drive (an enemy): its throttles and stance its controller's
    /// (`Scene::enemy_drive`, lane ai15's), zero while none is given (an idle enemy)
    pub enemy: bool,
    /// (lane aibody6) its anim sets shared with its controller's func_0057D710 plan (`sim::aitask::TakePlan`)
    pub take_sets: Option<std::sync::Arc<gamez::animset::AnimSets>>,
    /// (lane ai5) its PreTick half ran this frame at its AI's turn (`Scene::body_turn`)
    pub pre_turn: bool,
}

/// (lane aibody) What an enemy's controller hands its body for a frame (CSealCtrlAi::Tick's output, lane ai15's):
/// the throttles, the stance asked, m_fudge_velM and m_fudge_velW -- `sim::play::Input::ai`.
pub(crate) type Drive = ([f32; 4], Option<i32>, [f32; 3], [f32; 3]);

/// Lane ai13: CollidePlayers' state across frames (`collide.rs`).
#[derive(Default)]
pub(crate) struct CollideState {
    pub k: Option<crate::collide::CollideK>,
    /// the SEALs at this frame's and the last frame's PreTickAll (SensorPreTick reads the last's list)
    pub now: Option<Vec<crate::collide::Seen>>,
    pub last: Option<Vec<crate::collide::Seen>>,
    /// the player's m_check_player_collision as its last PreTick wrote it
    pub player_check: bool,
    /// the player's last collide this frame: its input, answer (None: skipped) and itself as a target then
    pub player: Option<(sim::players::Me, Option<sim::players::Out>, crate::collide::Seen)>,
    pub counts: crate::collide::Counts,
    pub refused_said: std::collections::BTreeSet<&'static str>,
    /// (lane ai14) every SEAL's body at this frame's start (the down probes' characters), the made SEALs' trees as
    /// first seen (by world child: `char_node` sets each posed part's node), each SEAL's satchel at its first frame,
    /// the PERSON material (OVL1 0x3FD328's name)
    pub bodies: Vec<crate::collide::ProbeBody>,
    pub clean: std::collections::HashMap<usize, gamez::chars::Seal>,
    pub satchel: std::collections::HashMap<usize, bool>,
    pub person: Option<usize>,
    /// (lane ai3) the player's materials (the rays' batch in `sense_pass`'s rest), taken at the first collide_seen
    pub mats: Option<sim::material::Materials>,
    /// (lane aibody2) the sensing pass's VU0 (the heads and necks: PartInSpace)
    pub vu0: Option<sim::body::Vu0>,
    /// (lane n24) a LAN round's remote SEAL as the target lists and the player's sightings see it
    pub lan: Option<LanSight>,
    /// (lane n24) bodies the sensing reads that the collision does not (the remote SEAL's: its own CollidePlayers is the
    /// online one, `Player::online`, and the down probe's characters would refuse it)
    pub extra: Vec<crate::collide::ProbeBody>,
}

/// (lane n24) A LAN round's remote SEAL for the target lists and the player's sightings: the two SEALs' teams (each its
/// owner's persona's: CZNetPersona's first word, TEAM_TERRORISTS 0x40000001 / TEAM_SEALS 0x80000100 -- not the campaign
/// mask the census loads) and where it stands this frame (place, state, quat, m_velW: the record's S line, or the
/// network's object eased by PreTick). Its census place is after the walk's SEALs (m_list: made after the local SEAL).
pub(crate) struct LanSight {
    pub my_team: u32,
    pub its_team: u32,
    pub now: Option<([f32; 3], i32, [f32; 4], [f32; 3])>,
    /// (lane n25) its posed parts (`lanremote::Body`: the neck the player's sensor ray aims at); None: not made
    pub parts: Option<sim::pose::Parts>,
    /// (lane n29) CZSealBody::Destroy'd (its client left): still in the census and the target lists, but dead and of no
    /// team (SetHealth(0), SetTeamMask(0): the records' `[sn] E 4294967295 2 1 1 0 0`)
    pub destroyed: bool,
}

impl LanSight {
    /// (lane n29) Its team mask and whether it is alive as the census holds them.
    pub fn team_alive(&self) -> (u32, bool) {
        if self.destroyed { (0, false) } else { (self.its_team, true) }
    }
}

/// (lane n24) The two personas' teams of a LAN record (its `[net]` lines): this console's (its persona's FullUpdate, the
/// object's first word) and the other console's (the persona object received). `key`: OVL2's software key pair.
pub(crate) fn lan_teams(log: &str, key: net::crypt::KeyPair) -> Result<(u32, u32), String> {
    use net::dme::{Dme, Record};
    let mut feed = net::recv::Feed::new(key);
    let mut mine = None;
    for line in log.lines() {
        if let Some(net::record::Event::Datagram(l)) = net::record::event(line)
            && l.dir == net::record::Dir::Out
            && let Ok(d) = feed.session.decode(l.peer(), &l.bytes)
            && let net::rt::Body::Dme(recs) = &d.body
        {
            for r in recs {
                if let Record::Dme(Dme::FullUpdate(u)) = r
                    && u.head.class == 1
                    && u.data.len() >= 4
                {
                    mine.get_or_insert(u32::from_le_bytes(u.data[0..4].try_into().unwrap()));
                }
            }
        }
        feed.line(line);
    }
    let me = feed.rx.my_client.ok_or("this console's client index not seen")? as i32;
    let theirs = feed.rx.objects.values().find(|o| o.class == 1 && o.owner != me).and_then(|o| o.data.get(0..4)).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    Ok((mine.ok_or("this console's persona not sent")?, theirs.ok_or("the other console's persona not received")?))
}

/// (lane n28) This console's own SEAL as a LAN record sends it (its SealState, class 0: the first FullUpdate out, then
/// the FieldUpdates out applied as a receiver does): the character type it was made as and its packed items
/// (`lan::seal::char_name` / `unpack_weapons`) at the end of the first datagram that leaves it named -- the player's kit,
/// whichever side the record is. (The full update goes out before the SEAL is made: no name, no items.)
pub(crate) fn lan_own_seal(log: &str, key: net::crypt::KeyPair) -> Result<(Vec<u8>, Vec<u8>), String> {
    use net::dme::{Dme, Record};
    let mut feed = net::recv::Feed::new(key);
    let mut obj: Option<(u16, Vec<u8>)> = None;
    for line in log.lines() {
        if let Some(net::record::Event::Datagram(l)) = net::record::event(line)
            && l.dir == net::record::Dir::Out
            && let Ok(d) = feed.session.decode(l.peer(), &l.bytes)
            && let net::rt::Body::Dme(recs) = &d.body
        {
            for r in recs {
                match r {
                    Record::Dme(Dme::FullUpdate(u)) if u.head.class == 0 && obj.is_none() => {
                        let size = net::schema::class(0).ok_or("SealState's class")?.size;
                        let mut data = vec![0u8; size];
                        for f in u.fields() {
                            let rg = net::recv::field_range(0, f.field).ok_or("a SealState field past the schema")?;
                            data[rg].copy_from_slice(&f.data);
                        }
                        obj = Some((u.head.index, data));
                    }
                    Record::Dme(Dme::FieldUpdate(u)) => {
                        if let Some((_, data)) = obj.as_mut().filter(|(ix, _)| *ix == u.index) {
                            for f in &u.fields {
                                let rg = net::recv::field_range(0, f.field).ok_or("a SealState field past the schema")?;
                                data[rg].copy_from_slice(&f.data);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some((_, data)) = &obj
                && !lan::seal::char_name(data).is_empty()
            {
                return Ok((lan::seal::char_name(data), lan::seal::unpack_weapons(data).iter().map(|w| w.0).collect()));
            }
        }
        feed.line(line);
    }
    Err("this console's SEAL never sent named".into())
}

/// (lane ai3) A part of the sensing frame (`Scene::sense_pass`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SensePart {
    PlayerPre,
    Ai(usize),
    Rest,
}

impl Scene {
    /// (lane n49) What the player's CheckDIShoot assist (func_005AB1C0) reads at the camera's tick, after the frame's
    /// SEALs ticked: the player's target list (`tlist::Live::assist_list`: its order, the flags the player's SensorTick
    /// left), each SEAL's team, life, sleep, whether an AI drives it and -- for a held one that passes those --
    /// GetTargetPosW (spinehi through the node, the body as its tick posed it: a follower's; another's None, refused if
    /// read); the camera's mtxWorldToScreen as the last RenderWorld's Update left it (the last frame's camera) and the
    /// world camera's fog. None: no free walk.
    pub(crate) fn assist_in(&self, player: &sim::play::Player) -> Option<crate::play::AssistIn> {
        let m = self.mz.as_ref()?;
        let f = m.free.as_ref()?;
        let me = f.seals.iter().position(|s| s.player)?;
        let live = self.tlive.as_ref()?;
        let world = self.world.as_ref()?;
        let screen = match m.last_cam {
            None => Err("GetScreenPos before the first RenderWorld (the camera's VU block not updated)"),
            Some(c) => match pkt::frame::frame_camera(world, &c, -1.0, self.regions) {
                Ok(cam) => Ok((cam.w2screen(), cam.p[pkt::camera::p::FOG_NEAR], cam.p[pkt::camera::p::FOG_FAR])),
                Err(_) => Err("the world camera's parameters (GetScreenPos's matrix) not read"),
            },
        };
        let Some(list) = live.assist_list(me) else {
            return Some(crate::play::AssistIn { targets: vec![], team: 0, screen: Err("the player's target flags (its sightings stopped being computed)") });
        };
        let team = live.ins.get(me).map_or(0, |s| s.team);
        let mut vu0: Option<Option<sim::body::Vu0>> = None;
        let mut targets = vec![];
        for (j, flags) in list {
            let Some(s) = j.and_then(|j| live.ins.get(j)) else {
                targets.push(sim::shoot::AssistTarget { is_seal: false, flags, ai: false, alive: false, team: 0, awake: false, pos: None });
                continue;
            };
            let j = j.unwrap();
            let x = self.followers.iter().find(|x| x.idx == j && x.refused.is_none());
            let alive = if j == me { player.body.alive } else { x.map_or(s.alive, |x| x.play.player.body.alive) };
            let ai = !s.player && !s.remote;
            let awake = !s.asleep;
            let read = flags & 0x200 != 0 && ai && alive && s.team & team == 0 && s.team & 0x20000 == 0 && awake;
            let pos = match x.filter(|_| read) {
                Some(x) => {
                    let v = vu0.get_or_insert_with(|| sim::body::Vu0::new(&self.ovl.ftscore));
                    let pl = &x.play.player;
                    v.as_mut().and_then(|v| sim::dipool::part_w(&pl.ps.parts, v, &sim::throw::node_matrix(&pl.quat.0, pl.pos), "spinehi").ok())
                }
                None => None,
            };
            targets.push(sim::shoot::AssistTarget { is_seal: true, flags, ai, alive, team: s.team, awake, pos });
        }
        Some(crate::play::AssistIn { targets, team, screen })
    }

    /// (lane ai13) Every SEAL of the walk's census as the target lists see it now (the frame's PreTickAll): the
    /// player, the followers (their bodies), the others (the census's place, their bodies' state; weight not
    /// computed). Kept as this frame's; the last frame's moved to `last`.
    pub(crate) fn collide_seen(&mut self, player: &mut sim::play::Player, child: usize, mats: &sim::material::Materials) -> Option<Vec<crate::collide::Seen>> {
        if self.collide.k.is_none() {
            self.collide.k = crate::collide::CollideK::new(&self.ovl.zsealetc);
            if self.collide.k.is_none() && self.collide.refused_said.insert("k") {
                eprintln!("[ai13] CollidePlayers' tunings (OVL2 0x64FCC0-0x64FCD0, 0x650A08) not read: the collide not run");
            }
        }
        let f = self.mz.as_ref()?.free.as_ref()?;
        let mut v = vec![];
        let mut fl = std::mem::take(&mut self.followers);
        let mut bodies = vec![];
        let mut player_id = None;
        let cs = &mut self.collide;
        if cs.mats.is_none() {
            cs.mats = Some(mats.clone());
        }
        if cs.person.is_none() {
            let name: Vec<u8> = self.ovl.ftscore.at(0x3FD328, 32).map(|b| b.iter().take_while(|&&c| c != 0).copied().collect()).unwrap_or_default();
            cs.person = Some(mats.resolve(&name));
        }
        // (lane ai14) a posed body's made tree as first seen, its satchel by its kit then
        let mut src = |c: usize, pl: &sim::play::Player| -> Option<crate::collide::BodySrc> {
            if !cs.clean.contains_key(&c) {
                let s = self.chars.as_ref()?.seals.iter().find(|s| s.0.child == c)?;
                cs.clean.insert(c, s.0.seal.clone());
            }
            let sat = *cs.satchel.entry(c).or_insert_with(|| crate::collide::satchel_worn(&pl.body.kit));
            Some(crate::collide::BodySrc::of(c, pl, sat))
        };
        for (j, s) in f.seals.iter().enumerate() {
            let id = j as u32 + 1;
            let x = if s.player {
                player_id = Some(id);
                let o = player.collide_other(false);
                let reach = crate::collide::reach(self.world.as_ref(), Some(child));
                bodies.push(crate::collide::ProbeBody { id, pos: o.pos, reach, src: src(child, player) });
                crate::collide::Seen { id, pos: o.pos, state: o.state, weight: Some(o.weight), ai: false, alive: player.body.alive, reach }
            } else if let Some(x) = fl.iter_mut().find(|x| x.idx == j && x.refused.is_none()) {
                let o = x.play.player.collide_other(true);
                let reach = crate::collide::reach(self.world.as_ref(), Some(x.play.child));
                bodies.push(crate::collide::ProbeBody { id, pos: o.pos, reach, src: src(x.play.child, &x.play.player) });
                crate::collide::Seen { id, pos: o.pos, state: o.state, weight: Some(o.weight), ai: true, alive: x.play.player.body.alive, reach }
            } else {
                let st = s.child.and_then(|c| self.ai_bodies.as_ref()?.state_of(c));
                let Some(st) = st else { continue };
                let reach = crate::collide::reach(self.world.as_ref(), s.child);
                bodies.push(crate::collide::ProbeBody { id, pos: s.pos, reach, src: None });
                crate::collide::Seen { id, pos: s.pos, state: if s.alive { st } else { 8 }, weight: None, ai: true, alive: s.alive, reach }
            };
            v.push(x);
        }
        self.collide.bodies = bodies;
        // (lane n50) func_0054D620's bodies for each driven SEAL's PreTick (UpdateStance's crouch and prone probes): the
        // others as this frame start has them -- every PreTick runs before any Tick. The cull's reach is the rays' longest
        // (1.2 x the fire point's 12-odd, prone's 11.2) with room; a body near that is not posed here refuses the probe
        if let Some(person) = self.collide.person {
            let (bodies, clean) = (&self.collide.bodies, &self.collide.clean);
            let pc = |id: u32, at: [f32; 3]| {
                crate::collide::probe_chars(bodies, clean, person, id, at, PROBE_54D620_REACH).map(|p| p.0).ok_or("func_0054D620's rays: a body near not posed here")
            };
            if let Some(id) = player_id {
                player.pre_chars = Some(pc(id, player.pos));
            }
            for x in fl.iter_mut().filter(|x| x.refused.is_none()) {
                x.play.player.pre_chars = Some(pc(x.idx as u32 + 1, x.play.player.pos));
            }
        }
        self.followers = fl;
        // lane sense4: UpdateTargetList at PreTickAll over m_list (the turrets, then the census), the places as above
        if let Some(live) = self.tlive.as_mut() {
            let ins: Vec<crate::tlist::SealIn> = f
                .seals
                .iter()
                .enumerate()
                .map(|(j, s)| crate::tlist::SealIn {
                    pos: v.iter().find(|x| x.id == j as u32 + 1).map_or(s.pos, |x| x.pos),
                    // the mask after the load (InitAiBrain's JoinTeam(26) for a Navy AI SEAL: the records' E lines)
                    team: client::mzfree::loaded_team(s),
                    alive: v.iter().find(|x| x.id == j as u32 + 1).map_or(s.alive, |x| x.alive),
                    player: s.player,
                    asleep: f.ctls.get(j).and_then(|k| k.as_ref()).is_some_and(|k| k.asleep),
                    // (lane aibody9) the suspended state's bits (its Tick's SetUpdateTargetList(false), the pop's back)
                    upd: f.ctls.get(j).and_then(|k| k.as_ref()).is_none_or(|k| k.update_targetlist),
                    inc: f.ctls.get(j).and_then(|k| k.as_ref()).is_none_or(|k| k.include_in_targetlist),
                    remote: false,
                    // m_aibit5: the entry's nofade, set for every Navy SEAL by InitAiBrain
                    nofade: s.nofade.map(|b| b || (!s.player && s.team & 2 != 0)),
                })
                .collect();
            // (lane n24) a LAN round: the personas' teams, the remote SEAL after the census (its body for the sensing only)
            let mut ins = ins;
            self.collide.extra.clear();
            if let Some(l) = self.collide.lan.as_ref() {
                for (x, s) in ins.iter_mut().zip(&f.seals) {
                    if s.player {
                        x.team = l.my_team;
                    }
                }
                if let Some((pos, st, quat, vel)) = l.now {
                    let (team, alive) = l.team_alive();
                    ins.push(crate::tlist::SealIn { pos, team, alive, player: false, asleep: false, upd: true, inc: true, remote: true, nofade: Some(false) });
                    // its parts: its own body's (`lanremote`); the player's pose only before it is made (a STAND-IN, said)
                    let src = crate::collide::BodySrc {
                        child: usize::MAX,
                        parts: l.parts.clone().unwrap_or_else(|| player.ps.parts.clone()),
                        quat,
                        held: None,
                        satchel: false,
                        look: None,
                        vel_w: vel,
                        node_pos: pos,
                        stance: st.max(0) as u32,
                        invisible: false,
                        aim: pos,
                    };
                    self.collide.extra.push(crate::collide::ProbeBody { id: f.seals.len() as u32 + 1, pos, reach: 0.0, src: Some(src) });
                }
            }
            let was = live.refused.is_none();
            live.recycle_time = self.recycle_time;
            live.tick(&ins, if self.replay_dt { self.sn4_dt } else { 1.0 / 60.0 });
            if was && let Some(r) = &live.refused {
                eprintln!("[sn4] the target lists stop: {r}");
            }
        }
        // (lane aibody14) the hearing's pool this frame (weapon_pre_tick's impacts, the event task's ageing, the fire, the
        // SEALs' own events) on the places just taken; each AI's EventTick then runs inside its SensorPreTick below
        if self.mz.is_some() && self.tlive.is_some() {
            self.hear_pool(self.sn4_dt);
        }
        self.collide.last = self.collide.now.take();
        self.collide.now = Some(v.clone());
        Some(v)
    }

    /// (lane ai3) The sensing frame in the game's order, a part at a time: `PlayerPre` -- the player's PreTick's
    /// UpdateViewCone and base SensorPreTick (before its body's picks); `Ai(j)` -- AI j's CSealCtrlAi::PreTick's sensing
    /// (a dozing or sleeping AI's EventTick alone; an awake one's SensorPreTick: AttackTick, the callout, EventTick, the
    /// sightings), run by the walk's `ai_tick` at AI j's turn, before its StateTick -- each AI's whole PreTick in turn,
    /// its draws straight on the game's stream (`rand`); `Rest` -- after every AI's PreTick: the rays, each AI's
    /// SensorTick, the player's PostTick, the Navy's queued choices. Its outputs written back on `fm` at once.
    /// Before lane ai3 the whole pass ran ahead of the player's PreTick on a copy of the stream, and the walk's ai_tick
    /// seated each AI's state draws after its share: an AI's sensing draws sat on the values of the state draws of the
    /// AIs before it (cb-die-1 frame 0: AIs 2-36's AttackTick draws each off by the earlier AIs' three).
    pub(crate) fn sense_pass(&mut self, part: SensePart, fm: &mut client::mzfree::Free, aimaps: Option<&sim::aimap::AiMaps>, rand: &mut client::particles::Rand, clock0: f32) -> Option<()> {
        let mut aws_out = None;
        // (lane ai20) the controllers' goals AttackTick left, written back with the alertness
        let mut goals_out: Vec<(usize, sim::goal::Goal)> = vec![];
        let mut pushes_out: (Vec<(usize, bool)>, u32) = (vec![], 0);
        let mut reloads_out: Vec<usize> = vec![];
        let f: &client::mzfree::Free = fm;
        let mut heard: Vec<(usize, sim::aitask::Ctl)> = vec![];
        if let Some(live) = self.tlive.as_mut() {
            // each awake AI's sightings while computable (none asked: `Live::ai_sight`), the camera's reach the world's
            // m_mid_plane plus SeeFarther's factor (the player's scope)
            let far = self.sn4_far;
            let mut seals: Vec<(u32, bool)> = f.seals.iter().map(|s| (client::mzfree::loaded_team(s), s.alive)).collect();
            // (lane n24) a LAN round: the personas' teams, the remote SEAL after the census
            if let Some(l) = self.collide.lan.as_ref() {
                for (x, s) in seals.iter_mut().zip(&f.seals) {
                    if s.player {
                        x.0 = l.my_team;
                    }
                }
                if l.now.is_some() {
                    seals.push(l.team_alive());
                }
            }
            let seals = seals;
            if self.collide.vu0.is_none() {
                self.collide.vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            }
            let bodies: Vec<&crate::collide::ProbeBody> = self.collide.bodies.iter().chain(self.collide.extra.iter()).collect();
            let (bodies, vu0) = (&bodies, &mut self.collide.vu0);
            // (lane aibody2) _GetTargetPerception's cone test: the AI's view cone (UpdateViewCone: its head, its look, the
            // node's back) against the target's neck, or the target's speed ahead, or -- a Navy SEAL -- near behind
            // (lane n48) `j` None: the AI's cone alone (AcquireAiAware's AwareConeContains)
            let mut cone_test = |i: usize, view: &sim::sense::View, team: u32, j: Option<usize>, dsq: f32, far: f32| -> Result<(sim::sense::Cone, Option<([f32; 3], [f32; 3])>), String> {
                let vu0 = vu0.as_mut().ok_or("the VU0 microcode")?;
                let body = |c: usize| bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref());
                let me = body(i).ok_or("the AI's body not posed (its head)")?;
                let look = me.look.ok_or("the AI's look turning (m_look: ScanTick's, not live)")?;
                let (head, m) = me.part_w(vu0, "head")?;
                let cone = sim::sense::view_cone_ai(head, sim::throw::rotate(&m, look), &m, view.visrange, view.fovtan);
                let Some(j) = j else { return Ok((cone, None)) };
                let tb = body(j).ok_or("the target's body not posed (its neck)")?;
                let (neck, _) = tb.part_w(vu0, "neck")?;
                let s = sim::sense::Sense { cone, visrange: view.visrange, team, navy: team & 2 != 0, far: Some(far), ..Default::default() };
                let (tteam, alive) = seals.get(j).copied().ok_or("the target not in the census")?;
                let t = sim::sense::Target { dist_sq: dsq, ty: 2, team: tteam, alive, neck, vel_xz: [tb.vel_w[0], tb.vel_w[2]], ..Default::default() };
                // RequestRay's eye: GetHeadPosW (the AI's head, as the cone's point: the same pose)
                let r = sim::sense::perceives(&s, &t, false).map_err(|e| e.to_string())?;
                if std::env::var("AB_RAYS").is_ok() && i >= 4 {
                    let (inside, dot) = cone.contains(neck);
                    eprintln!("[ab] cone {i}->{j}: d {:.0} in {inside} dot {dot:.0} h {:.0} head {head:?} dir {:?} neck {neck:?} -> {r}", dsq.sqrt(), cone.height, cone.dir);
                }
                Ok((cone, r.then_some((head, neck))))
            };
            let dt = self.sn4_dt;
            // (theMission's clock as the frame's start had it: the pass ran ahead of CMission::Tick's += dT before lane ai3)
            let clock = clock0;
            let awake: Vec<usize> = (0..f.seals.len())
                // (lane aibody9) a dozing AI's PreTick returns before SensorPreTick too (now that the doze's push is
                // computed, its controller is not refused)
                // (lane n50) and alive: a dead AI's PreTick takes its dead arm (`Live::dead_tick`)
                .filter(|&j| f.seals[j].alive && matches!(f.ctls.get(j), Some(Some(k)) if !k.asleep && !k.snoozing && k.refused.is_none() && !k.pretick_held(f.ai_enabled)))
                .collect();
            // (lane aibody5) an awake AI whose controller is refused senses nothing more here: said once, as its sightings' loss
            // (lane ai18's "Road3 stops checking the player after frame 3" was this: its controller refused by the walk)
            for (j, k) in f.ctls.iter().enumerate() {
                if let Some(k) = k.as_ref().filter(|k| !k.asleep)
                    && let Some(r) = &k.refused
                    && !live.sight_lost.contains_key(&j)
                {
                    eprintln!("[ab5] {}: its sightings stop: its controller refused: {r}", String::from_utf8_lossy(&f.seals[j].name));
                    live.sight_lost.insert(j, format!("its controller refused: {r}"));
                }
            }
            // (lane aibody4) OnSetTargetVisible's reactions applied: each awake AI's m_aware worked on a copy (written back
            // after the pass), SensorChance's draws from the game's rand (a copy, put back), the player's 0x400 reads
            let mut aws: std::collections::HashMap<usize, sim::aware::Aware> =
                awake.iter().filter_map(|&j| Some((j, f.ctls.get(j)?.as_ref()?.aware))).collect();
            let rnd = std::cell::RefCell::new(Some(*rand));
            let delay = f.ai_consts.as_ref().and_then(|c| c.aware_delay());
            let master = f.follow.master_body;
            let player_at = f.seals.iter().position(|s| s.player);
            let ctl_view: Vec<Option<(Option<i32>, Option<String>)>> = f.ctls.iter().map(|k| k.as_ref().map(|k| (k.stack.as_ref().map(|s| s.top()), k.refused.clone()))).collect();
            let ai_body = f.follow.ai_body.clone();
            let kit = move |t: usize| -> Result<(bool, i32), String> {
                if Some(t) == player_at {
                    // the player's controller is no AI (GetSealCtrlAi 0: not rushing); GetWeaponState the kit's weapon's
                    let (_, w, _) = master.ok_or("the player's weapon state not given")?;
                    Ok((false, w))
                } else {
                    // (lane aibody15) an AI SEAL's: AiStateIs(RUSH) its stack's top, GetWeaponState its body's as the
                    // frame's start has it (`ai_body`, the masters' words)
                    let k = ctl_view.get(t).and_then(|k| k.as_ref()).ok_or("an AI SEAL's AiStateIs(AI_STATE_RUSH): no controller")?;
                    if let Some(r) = &k.1 {
                        return Err(format!("an AI SEAL's AiStateIs(AI_STATE_RUSH): its controller refused ({r})"));
                    }
                    let top = k.0.ok_or("an AI SEAL's AiStateIs(AI_STATE_RUSH): its stack not computed")?;
                    let (_, w, _) = ai_body.get(&t).copied().ok_or("an AI SEAL's GetWeaponState: its body not ticked")?;
                    Ok((top == sim::stack::RUSH, w))
                }
            };
            let tbody = |c: usize| -> Option<([f32; 3], [f32; 3])> {
                let b = bodies.iter().find(|b| b.id == c as u32 + 1)?.src.as_ref()?;
                let m = sim::throw::node_matrix(&b.quat, b.node_pos);
                Some((b.node_pos, [m[8], m[9], m[10]]))
            };
            // (lane n48) EnemyCallout's clock: a SEAL's m_posW, m_quat, m_velW; CQuat::Apply on a VU0 of its own
            let tmotion = |c: usize| -> Option<([f32; 3], [f32; 4], [f32; 3])> {
                let b = bodies.iter().find(|b| b.id == c as u32 + 1)?.src.as_ref()?;
                Some((b.node_pos, b.quat, b.vel_w))
            };
            let mut callout_vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            let mut apply = |q: &sim::body::Quat, p: [f32; 3]| callout_vu0.as_mut()?.apply(q, p);
            let mut chance = |p: f32| -> bool {
                struct R<'a>(&'a mut client::particles::Rand);
                impl sim::airand::Rand for R<'_> {
                    fn rand(&mut self) -> i32 {
                        self.0.next()
                    }
                }
                rnd.borrow_mut().as_mut().is_some_and(|r| sim::airand::chance(p, &mut R(r)))
            };
            // (lane aibody8) a raw draw (SetAiEvent's Rfloat(1, 3)); None without the game's stream
            let mut draw = || -> Option<i32> { rnd.borrow_mut().as_mut().map(|r| r.next()) };
            // (lane ai19) AttackTick's gate tunings
            let gate_k = sim::airand::GateConsts::new(&self.ovl.zsealetc);
            // (lane ai20) the tail's spots (GetTargetPosW: spinehi through the node) on a VU0 of their own (the cone
            // test's holds the sensing pass's), the items' muzzle velocities
            let mut spot_vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            let combat = self.combat.as_ref();
            let muzzle = |item: u8| combat.and_then(|c| c.muzzle(item));
            let sense_k = sim::airand::SensorConsts::new(&self.ovl.zsealetc);
            let grenade_k = sim::airand::GrenadeConsts::new(&self.ovl.zsealetc);
            // (lane aibody14) EventTick's GetTargetPosW (func_00572240's take): spinehi on a VU0 of its own
            let mut hear_vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            let mut hspot = |c: usize| -> Result<[f32; 3], String> {
                let vu0 = hear_vu0.as_mut().ok_or("the VU0 microcode")?;
                let b = bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref()).ok_or("GetTargetPosW: the shooter's body not posed")?;
                Ok(b.part_w(vu0, "spinehi")?.0)
            };
            // (lane aibody15) each body's m_1458 (HandleEvent's comrade's shot)
            let haim = |c: usize| bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref()).map(|s| s.aim);
            // (lane aibody23) HandleEvent's visible event: the AI's view cone as the sightings' cone test makes it (this
            // frame's UpdateViewCone: its head, its look, the node), on a VU0 of its own
            let mut cone_vu0 = sim::body::Vu0::new(&self.ovl.ftscore);
            let mut hcone = |i: usize, view: &sim::sense::View| -> Result<sim::sense::Cone, String> {
                let vu0 = cone_vu0.as_mut().ok_or("the VU0 microcode")?;
                let me = bodies.iter().find(|b| b.id == i as u32 + 1).and_then(|b| b.src.as_ref()).ok_or("the AI's body not posed (its head)")?;
                let look = me.look.ok_or("the AI's look turning (m_look: ScanTick's, not live)")?;
                let (head, m) = me.part_w(vu0, "head")?;
                Ok(sim::sense::view_cone_ai(head, sim::throw::rotate(&m, look), &m, view.visrange, view.fovtan))
            };
            // (lane aibody23) func_00558AE0's HasSniperRifle: the AI body's kit (as the target state's StayPut reads it) at
            // the pass's start (the pass's own work on a body -- its sightings' reactions -- does not change its kit)
            let snipers: Vec<Option<bool>> = (0..f.seals.len())
                .map(|i| {
                    self.followers.iter().find(|x| x.idx == i && x.refused.is_none()).map(|b| {
                        let kit = &b.play.player.body.kit;
                        kit.cur().is_some_and(|w| sim::zoom::id_type(w.id) == 101) && kit.cur_item_has_ammo()
                    })
                })
                .collect();
            let hsniper = |i: usize| snipers.get(i).copied().flatten();
            // (lane aibody14) the AI's EventTick on a copy of its controller (its alertness the pass's), the pass's rand
            macro_rules! event_tick {
                ($j:expr) => {
                    if let Some(Some(c0)) = f.ctls.get($j) {
                        let mut c = c0.clone();
                        if let Some(a) = aws.get(&$j) {
                            c.aware = *a;
                        }
                        let mut rb = rnd.borrow_mut();
                        match (rb.as_mut(), self.aimaps.as_ref()) {
                            (Some(r), Some(maps)) => crate::hear::hear_ai(&mut self.hear, $j, &mut c, f, live, maps, r, &mut hspot, &haim, &mut hcone, &hsniper),
                            _ => {
                                self.hear.lost.entry($j).or_insert_with(|| "hearing: the game's rand or the AI maps not read".into());
                            }
                        }
                        drop(rb);
                        if let Some(a) = aws.get_mut(&$j) {
                            *a = c.aware;
                        }
                        heard.push(($j, c));
                    }
                };
            }
            // CSealCtrlAi::PreTick for each AI in the census's (entity) order: a dozing or sleeping AI's EventTick alone
            // (PreTick's own branch), an awake one's SensorPreTick (AttackTick, the callout, EventTick, the sightings)
            // (lane ai3) one AI's at a time (`SensePart::Ai`): the walk's ai_tick runs each AI's whole PreTick in turn
            for j in (0..f.seals.len()).filter(|&j| part == SensePart::Ai(j)) {
                if !awake.contains(&j) {
                    // (lane n50) PreTick's dead arm (after the suspended arm's early return): the spray alone
                    if !f.seals[j].alive
                        && matches!(f.ctls.get(j), Some(Some(k)) if k.refused.is_none() && !(k.stack.as_ref().is_some_and(|st| st.is(sim::stack::SUSPENDED)) && k.pretick_held(f.ai_enabled)))
                    {
                        // (lane n50) in stateDead the controller's PreTick (and its dead arm) is not called
                        if client::mzfree::dying(&f.follow, j, false) == Some(false) {
                            continue;
                        }
                        let navy = client::mzfree::loaded_team(&f.seals[j]) & 2 != 0;
                        let body = self.followers.iter_mut().find(|x| x.idx == j && x.refused.is_none()).map(|x| &mut x.play);
                        let had = live.attack_refused.contains_key(&j);
                        if let Err(e) = live.dead_tick(j, navy, body, dt)
                            && !had
                        {
                            eprintln!("[n50] seal {j}: {e}");
                        }
                        continue;
                    }
                    // (lane aibody25) PreTick's suspended arm returns before EventTick
                    if matches!(f.ctls.get(j), Some(Some(k)) if k.refused.is_none() && (k.asleep || k.snoozing) && !k.pretick_held(f.ai_enabled)) {
                        event_tick!(j);
                    }
                    continue;
                }
                let s = &f.seals[j];
                let k = f.ctls[j].as_ref().unwrap();
                if live.sight_lost.contains_key(&j) {
                    event_tick!(j);
                    continue;
                }
                // (lane ai18) AttackTick, SensorPreTick's first call: its trigger words seeded from the making
                if !live.attack.contains_key(&j)
                    && let Some(Ok(tr)) = self.ai_trig.get(&s.name)
                {
                    live.attack.insert(j, crate::tlist::Attack { tr: *tr, spray: 0.0, fire: Default::default(), dicipline: sim::aware::Decay { value: 1.0, goal: 1.0, exponential: false }, last_shots: 0, m770: 0.0 });
                }
                {
                    // (lane ai24) the pursuit's m_flags (CanAttack's) from its words
                    let pf = k.spursue.map(|p| p.m.flags);
                    let states = k.stack.as_ref().map(|st| st.kinds.iter().map(|&s| (s, if s == sim::stack::PURSUE { pf } else { None })).collect());
                    let body = self.followers.iter_mut().find(|x| x.idx == j && x.refused.is_none()).map(|x| &mut x.play);
                    let mut draw = || rnd.borrow_mut().as_mut().map_or(0, |r| r.next());
                    let navy = client::mzfree::loaded_team(s) & 2 != 0;
                    let had = live.attack_refused.contains_key(&j);
                    let mut goal = k.goal;
                    let face = tbody(j).map(|(_, r)| [-r[0], -r[2]]);
                    let mut spot = |c: usize| -> Result<([f32; 3], [f32; 3], u32), String> {
                        let vu0 = spot_vu0.as_mut().ok_or("the VU0 microcode")?;
                        let b = bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref()).ok_or("the body not posed")?;
                        let (p, _) = b.part_w(vu0, "spinehi")?;
                        Ok((p, b.vel_w, b.stance))
                    };
                    let row0 = f.ai_consts.as_ref().and_then(|c| c.difficulty_table.map(|t| t[c.difficulty as usize][0]));
                    let acc = match (k.params.get(&4).map(|&v| f32::from_bits(v)).or(k.ai_params.map(|p| p.accuracy)), combat.map(|c| c.hit.contains(&j))) {
                        (None, _) => Err("m_aiParams.accuracy not read (InitAiBrain's merge)".to_string()),
                        (_, None) => Err("m_dicipline: the rounds' hits not known (no combat)".to_string()),
                        // (lane n50) m_70c is the trigger words' `dicipline` (OnWeaponHit's multiply carried: Scene::owh_enemy)
                        (_, Some(true)) if std::env::var_os("N50_NO_OWH_ALERT").is_some() => Err("m_dicipline: the AI was hit by a round (OnWeaponHit's multiply and its decay not carried)".to_string()),
                        (Some(a), Some(_)) => Ok((a, 1.0)),
                    };
                    let r = live.attack_tick(
                        j,
                        crate::tlist::AttackIn {
                            navy,
                            dt,
                            clock,
                            states,
                            body,
                            rand: &mut draw,
                            k: gate_k,
                            ctl: Some(k),
                            maps: aimaps,
                            goal: Some(&mut goal),
                            face,
                            spot: Some(&mut spot),
                            muzzle: Some(&muzzle),
                            row0,
                            acc,
                            grenade: grenade_k,
                            hit: combat.map(|c| c.hit.contains(&j)),
                        },
                    );
                    goals_out.push((j, goal));
                    // (lane ai22) the AI's Tick later this frame: DecayTick(&m_dicipline) (asleep, dozing or refused: no Tick)
                    if !k.snoozing && k.refused.is_none()
                        && let Some(gk) = gate_k.as_ref()
                    {
                        live.dicipline_tick(j, navy, gk, dt);
                    }
                    if let (Err(e), false, true) = (&r, had, live.attack_refused.contains_key(&j)) {
                        eprintln!("[ai18] {}: AttackTick stops (frame {}): {e}", String::from_utf8_lossy(&s.name), live.frames);
                    }
                    // (lane ai26) SensorPreTick's callout, after AttackTick
                    if let Some(sk) = sense_k.as_ref()
                        && let Err(e) = live.sense_callout(
                            j,
                            navy,
                            clock,
                            k.ai_params.map(|p| p.training),
                            sk,
                            &mut draw,
                            grenade_k.as_ref(),
                            self.followers.iter().find(|x| x.idx == j && x.refused.is_none()).map(|x| &x.play.player.body.kit),
                            k.stack.as_ref().map(|s| s.top()),
                            combat.map(|c| c.hit.contains(&j)),
                        )
                    {
                        eprintln!("[ai26] {}: {e} (frame {})", String::from_utf8_lossy(&s.name), live.frames);
                    }
                }
                event_tick!(j);
                let k = f.ctls[j].as_ref().unwrap();
                let team = client::mzfree::loaded_team(s);
                let navy = team & 2 != 0;
                // (lane n48) AcquireAiAware's friends: every other AI SEAL (the player's GetSealCtrlAi is 0), its
                // m_aware as the pass has it (an awake AI's copy, else its controller's)
                let friends: Vec<crate::tlist::Friend> = (0..f.seals.len())
                    .filter(|&o| o != j && !f.seals[o].player)
                    .filter_map(|o| {
                        let c = f.ctls.get(o)?.as_ref()?;
                        let aware = match (&c.refused, aws.get(&o)) {
                            (_, Some(a)) => Ok(*a),
                            (Some(r), None) => Err(format!("its controller refused ({r})")),
                            (None, None) => Ok(c.aware),
                        };
                        Some(crate::tlist::Friend { census: o, aware, navy: client::mzfree::loaded_team(&f.seals[o]) & 2 != 0 })
                    })
                    .collect();
                let aw = aws.get_mut(&j).unwrap();
                let target_delay = k.view.and(k.ai_params).map(|p| p.target_delay);
                let mut side = crate::tlist::Side { aware: aw, navy, team, delay, target_delay, clock, kit: &kit, body: &tbody, motion: &tmotion, apply: &mut apply, chance: &mut chance, top: k.stack.as_ref().map(|s| s.top()), draw: &mut draw, stun: k.stack.as_ref().map(|s| s.kinds.contains(&sim::stack::STUNRESPONSE)), own_stance: self
                    .followers
                    .iter()
                    .find(|x| x.idx == j && x.refused.is_none())
                    .map(|x| x.play.player.body.get_stance(&x.play.setup.ctx(), true).map_err(|e| e.to_string())) };
                let r = match far {
                    Some(far) => {
                        let view = k.view;
                        let ct = std::cell::RefCell::new(&mut cone_test);
                        let view = view.as_ref();
                        let mut acone = || -> Result<sim::sense::Cone, String> { Ok((ct.borrow_mut())(j, view.ok_or("no view")?, team, None, 0.0, far)?.0) };
                        let mut acq = crate::tlist::Acquire { friends: &friends, maps: aimaps, cone: &mut acone };
                        live.ai_sight(j, view, team, far, &seals, dt, &mut |t, d| Ok((ct.borrow_mut())(j, view.ok_or("no view")?, team, Some(t), d, far)?.1), &mut acq, &mut side)
                    }
                    None => Err("the world camera's m_mid_plane".into()),
                };
                if let Err(e) = r {
                    eprintln!("[sn4] {}: its sightings stop being computed: {e}", String::from_utf8_lossy(&s.name));
                }
            }
            // (lane aibody7) the player's PreTick: UpdateViewCone from the camera (its last SetMatrix, the frame before; the
            // height the view range x m_zoom_range) and the base SensorPreTick over its list as this frame's update left it
            let me_at = f.seals.iter().position(|s| s.player);
            let pview = self.pview;
            let pk = sim::sense::PlayerConeK::new(&self.ovl.zsealetc);
            let vc = sim::sense::ViewConsts::new(&self.ovl.zsealetc);
            let wmid = self.world.as_ref().and_then(sim::play::world_mid_plane);
            // (lane n50) CSealCtrl's constructor's SetViewRange(1000) -- capped by the camera's reach AS IT WAS THEN -- and
            // SetViewFOV are the player's only ones (InitAiBrain's are the AI's; ReCreate keeps the controller): taken once.
            // Recomputed every frame, the world camera's mid plane as it moved (cb-shoot-5 f820-849: 850 -> 1200, while the
            // HUD shows RANGE(m); what moves it not chased) raised the player's range 807.5 -> 1000, and it asked rays at
            // Road1 (940 off) the game's never did (the record's first player ray is 1011), which set the pool's rotation
            let pvis = match self.player_vis {
                Some(x) if std::env::var("N50_PVIS_LIVE").is_err() => Some(x),
                _ => {
                    let x = vc.zip(wmid).map(|(vc, m)| {
                        (sim::sense::set_view_range(&vc, 1000.0, sim::sense::view_far(Some(m))), sim::sense::set_view_fov(&vc, 1.3962634).1)
                    });
                    self.player_vis = x;
                    x
                }
            };
            if let (Some(me), true, true) = (me_at, live.seeded, part == SensePart::PlayerPre) {
                let cone = (|| -> Result<sim::sense::Cone, String> {
                    let (m, zoom, _) = pview.ok_or("the player's view not given")?;
                    let m = m.ok_or("the game camera (appCamera->m_bc the player) not run")?;
                    let k = pk.ok_or("UpdateViewCone's statics (OVL2 0x650A78) not read")?;
                    let (vr, ft) = pvis.ok_or("the player's view range (SetViewRange: the world camera's plane)")?;
                    Ok(sim::sense::view_cone_player(&k, &m, vr, ft, zoom))
                })();
                let vr = pvis.map_or(0.0, |x| x.0);
                let pc = cone.as_ref().ok().copied();
                let mut perceive = |j: usize, dsq: f32| -> Result<Option<([f32; 3], [f32; 3])>, String> {
                    let vu0 = vu0.as_mut().ok_or("the VU0 microcode")?;
                    let body = |c: usize| bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref());
                    let c = pc.ok_or("no cone")?;
                    let tb = body(j).ok_or("the target's body not posed (its neck)")?;
                    let (neck, _) = tb.part_w(vu0, "neck")?;
                    let (tteam, alive) = seals.get(j).copied().ok_or("the target not in the census")?;
                    let dozing = f.ctls.get(j).and_then(|k| k.as_ref()).is_some_and(|k| k.asleep || k.snoozing);
                    let s = sim::sense::Sense { cone: c, visrange: vr, far, ..Default::default() };
                    let t = sim::sense::Target { dist_sq: dsq, ty: 2, team: tteam, alive, neck, vel_xz: [tb.vel_w[0], tb.vel_w[2]], ..Default::default() };
                    if !sim::sense::perceives_player(&s, &t, dozing).map_err(|e| e.to_string())? {
                        return Ok(None);
                    }
                    // RequestRay's eye: the player's GetHeadPosW
                    let pb = body(me).ok_or("the player's body not posed (its head)")?;
                    let (head, _) = pb.part_w(vu0, "head")?;
                    Ok(Some((head, neck)))
                };
                let was = live.player.lost.is_none();
                if let (Err(e), true) = (live.player_pre_tick(me, cone, vr, dt, &mut perceive), was) {
                    eprintln!("[ab7] the player's sightings stop being computed (frame {}): {e}", live.frames);
                }
            }
            // (lane ai3) the rest of the sensing frame after every AI's PreTick: the rays, SensorTick (each AI's entity tick), the
            // player's PostTick, the Navy's queued choices
            if part == SensePart::Rest {
            // (lane aibody3) target_pretick: the pool's registered rays answered by the world's delayed batch (type 2,
            // every region, character hits off, the viewer's node ignored: no SEAL body is in the world's walk)
            if let (Some(w), Some(_)) = (self.world.as_ref(), live.seeded.then_some(())) {
                let assets = &self.engine.assets;
                let mut vu0 = vu0.as_mut();
                live.rays_pre_tick(dt, &mut |rays| {
                    let Some(vu0) = vu0.as_deref_mut() else { return vec![] };
                    if rays.is_empty() {
                        return vec![];
                    }
                    let mut col = sim::collide::Collide::new(w, assets);
                    col.materials = self.collide.mats.as_ref();
                    let mut sets: Vec<_> = rays
                        .iter()
                        .map(|r| sim::collide::Set { word0: 2, tail: r.tail, tip: r.tip, buf: sim::dipool::HITS, mask: u32::MAX, ignore: None, hits: vec![] })
                        .collect();
                    let ign = vec![std::ptr::null(); sets.len()];
                    col.batch(vu0, &mut sets, &ign);
                    sets.iter()
                        .map(|s| {
                            s.hits
                                .iter()
                                .map(|h| sim::vis::Hit { pos: h.pos, material: h.material() as i32, node: String::from_utf8_lossy(&h.node).into_owned(), seal: 0, under: false })
                                .collect()
                        })
                        .collect()
                });
            }
            // CSealCtrl::SensorTick (each AI's entity tick): the registered rays taken and answered. The target's speed and
            // stance are the frame's start (said: the game reads them where its tick order leaves them)
            let (w, c) = (sim::vis::weights(), self.sight_k.as_ref());
            let sightk = c.copied();
            let maps = aimaps;
            let lights = self.light_grid.as_ref();
            // (lane n50) the d pass in the entity order: the player's PrePostTick (its sightings' Notify(0) -> ShareTarget,
            // which puts each Navy SEAL's own target back to its entry's flags) BEFORE the AIs' SensorTicks -- cb-shoot-5
            // 1573: bravo1's ray at Road1 set its own target's 0x800 and the player's share took it off again before 1574's
            // AttackTick (the record's `Ta C dp 1` after `[sim] Aq`, its `W 1 6` after the player's `d`). Control
            // N50_PLAYER_LATE=1 (delete at merge): the AIs first
            let player_late = std::env::var_os("N50_PLAYER_LATE").is_some();
            for phase in 0..2u8 {
            if (phase == 0) == player_late {
                for &j in &awake {
                    let s = &f.seals[j];
                    let k = f.ctls[j].as_ref().unwrap();
                    if live.sight_lost.contains_key(&j) {
                        continue;
                    }
                    let team = client::mzfree::loaded_team(s);
                    let navy = team & 2 != 0;
                    let group = k.group;
                    // (lane aibody24) the AI's m_aiParams as InitAiBrain leaves them (the difficulty's columns: visual_sens x
                    // column 4 -- 0.95 on m51, the records' sens 0x1.e66666p-2 = 0.475 grouped -- visual_range x column 7; a
                    // Navy SEAL's 1.25 + 0.1 x difficulty): the controller's, not the seal's merged ones (the merged params, 0.5,
                    // differ from every record's enemy sens)
                    let params = k.view.and(k.ai_params);
                    let body = |c: usize| bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref());
                    let world = self.world.as_ref();
                    let mut inputs = |t: usize, d: f32, tail: [f32; 3], tip: [f32; 3]| -> Result<sim::sight::Inputs, String> {
                        let (vision, cs) = sightk.ok_or("SensorTick's constants or the mission's vision not read")?;
                        let p = params.ok_or("the AI's m_aiParams (InitAiBrain's, the difficulty table) not read")?;
                        let grouped = group.ok_or("InGroup not known (visual_sens halved in a group)")?;
                        let tb = body(t).ok_or("the target's body not posed")?;
                        let maps = maps.ok_or("no AI maps")?;
                        let lights = lights.ok_or("the world's light grid")?;
                        let world = world.ok_or("no world")?;
                        let v = tb.vel_w;
                        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        let pos = tb.node_pos;
                        // GetFogVisibility(tail, tip) is asked only with the mission's fog weight on (m51's 0): the camera's fog
                        // terms are not read here
                        if vision.fog != 0.0 {
                            return Err("the mission's fog weight on: GetFogVisibility (the world camera's fog) not read".into());
                        }
                        let line = sim::sight::line_visibility(maps, tail, tip, 1).map_err(|e| e.to_string())?;
                        let light = sim::sight::entity_light_at(&vision, maps, lights, &world.global_light, pos, maps.location(pos)).map_err(|e| e.to_string())?;
                        let max = if cs.min_range > p.visual_range { cs.min_range } else { p.visual_range };
                        Ok(sim::sight::Inputs {
                                left: 0.0,
                                range: d.sqrt(),
                                item190: false,
                                max,
                                inv: 1.0 / max,
                                speed,
                                vis: 0.0,
                                stance: Some(tb.stance),
                                light,
                                line,
                                fog: vision.fog,
                                fog_vis: 0.0,
                                flags: 0,
                            sens: if grouped { p.visual_sens * 0.5 } else { p.visual_sens },
                        })
                    };
                    let Some(mats) = self.sight_mats.as_ref() else { break };
                    let Some((_, cs)) = sightk else { break };
                    let invisible = |t: usize| body(t).is_some_and(|b| b.invisible);
                    let aw = aws.get_mut(&j).unwrap();
                    let target_delay = k.view.and(k.ai_params).map(|p| p.target_delay);
                    let mut side = crate::tlist::Side { aware: aw, navy, team, delay, target_delay, clock, kit: &kit, body: &tbody, motion: &tmotion, apply: &mut apply, chance: &mut chance, top: k.stack.as_ref().map(|s| s.top()), draw: &mut draw, stun: k.stack.as_ref().map(|s| s.kinds.contains(&sim::stack::STUNRESPONSE)), own_stance: self
                        .followers
                        .iter()
                        .find(|x| x.idx == j && x.refused.is_none())
                        .map(|x| x.play.player.body.get_stance(&x.play.setup.ctx(), true).map_err(|e| e.to_string())) };
                    let r = live.ai_sense_tick(j, live.frames, mats, &w, &cs, &mut inputs, &invisible, &mut side);
                    if let Err(e) = r {
                        eprintln!("[sn4] {}: its sightings stop being computed: {e}", String::from_utf8_lossy(&s.name));
                    }
                }
            } else {
                // (lane aibody7) the player's PostTick: the base SensorTick with its own m_aiParams (visual_sens 2: CSealCtrl::Initalize's,
                // visual_range SetViewRange's), no group; a seen enemy tells the Navy squads (Notify(0) -> ShareTarget)
                if let (Some(me), Some(mats), Some((vision, cs))) = (me_at, self.sight_mats.as_ref(), sightk)
                    && live.player.lost.is_none()
                {
                    let item190 = pview.is_some_and(|v| v.2);
                    let vr = pvis.map(|x| x.0);
                    let body = |c: usize| bodies.iter().find(|b| b.id == c as u32 + 1).and_then(|b| b.src.as_ref());
                    let world = self.world.as_ref();
                    let mut inputs = |t: usize, d: f32, tail: [f32; 3], tip: [f32; 3]| -> Result<sim::sight::Inputs, String> {
                        let vr = vr.ok_or("the player's view range")?;
                        let tb = body(t).ok_or("the target's body not posed")?;
                        let maps = maps.ok_or("no AI maps")?;
                        let lights = lights.ok_or("the world's light grid")?;
                        let world = world.ok_or("no world")?;
                        // (lane n48) |m_velW| as the player's PostTick finds it: every SEAL's PreTick has run -- ComputeNextPosition
                        // dropped the y of one whose top blend neither loops nor keeps UseVelY (`sim::play`'s CNP) -- and no AI's
                        // PrePostTick has put it back (the player's is the d pass's first). A follower's body ticks after the sensing
                        // here, so the drop is taken from its stack as it stands (its own PreTick not run: a top it changes there is
                        // not seen) -- cb-shoot-3's SEAL 6: 0.867 at 1492-1493, not the frame start's 1.093
                        let now = self.followers.iter().find(|x| x.idx == t && x.refused.is_none()).map(|x| {
                            let mut v = x.play.player.vel_w;
                            if x.play.player.body.cnp_drops_y(&x.play.setup.ctx()) {
                                v[1] = 0.0;
                            }
                            v
                        });
                        let v = now.unwrap_or(tb.vel_w);
                        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        if vision.fog != 0.0 {
                            return Err("the mission's fog weight on: GetFogVisibility (the world camera's fog) not read".into());
                        }
                        let line = sim::sight::line_visibility(maps, tail, tip, 1).map_err(|e| e.to_string())?;
                        let light = sim::sight::entity_light_at(&vision, maps, lights, &world.global_light, tb.node_pos, maps.location(tb.node_pos)).map_err(|e| e.to_string())?;
                        let max = if cs.min_range > vr { cs.min_range } else { vr };
                        Ok(sim::sight::Inputs { left: 0.0, range: d.sqrt(), item190, max, inv: 1.0 / max, speed, vis: 0.0, stance: Some(tb.stance), light, line, fog: vision.fog, fog_vis: 0.0, flags: 0, sens: sim::sense::PLAYER_VISUAL_SENS })
                    };
                    let invisible = |t: usize| body(t).is_some_and(|b| b.invisible);
                    match live.player_sense_tick(me, live.frames, mats, &w, &cs, &mut inputs, &invisible) {
                        Ok(told) => {
                            // a seen enemy's Notify(0) (CSealCtrl::OnSetTargetVisible, every visible take, no m_UnitsSeenBy gate):
                            // (lane aibody16) Alpha's DistributeNotify -> ShareTarget over squads 2, 3 and 1 -- the Navy's
                            // SetTarget (its ChooseWeapon queued) applied; refused, every Navy AI's sightings stop
                            for t in told {
                                let r = live.player_notify(me, t, clock).and_then(|_| {
                                    // (lane aibody18) each Navy SEAL's SetTarget ChooseWeapon run where the ShareTarget made it --
                                    // inside the player's PostTick, func_00565D30's draws on the pass's stream in the squads' order
                                    for (c, range) in std::mem::take(&mut live.navy_choose) {
                                        let x = self.followers.iter_mut().find(|x| x.idx == c && x.refused.is_none()).ok_or("ChooseWeapon: the Navy SEAL's body (its kit) not made")?;
                                        let mut rb = rnd.borrow_mut();
                                        let r = rb.as_mut().ok_or("ChooseWeapon: the game's rand not read")?;
                                        let mut rd = || r.next();
                                        live.navy_choose_run(c, range, &mut x.play, &mut rd).map_err(|e| format!("a Navy SEAL's SetTarget (census {c}): {e}"))?;
                                    }
                                    Ok(())
                                });
                                if let Err(e) = r {
                                    for &m in &awake {
                                        if m != me && seals.get(m).is_some_and(|x| x.0 & 2 != 0) {
                                            live.sight_lost.entry(m).or_insert_with(|| format!("the player's sighting of census {t} told the squads (CSealUnit::Notify(0) -> ShareTarget): {e}"));
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => eprintln!("[ab7] the player's sightings stop being computed (frame {}): {e}", live.frames),
                    }
                }
            }
            }
            live.rays_post_tick();
            // (lane aibody16) the Navy SEALs' SetTarget ChooseWeapon(CAiWepHint(range), m_mode 1) on each body's kit, as
            // the pass queued them: the best item ([`sim::sreload::choose_weapon_hint`]); in hand, SetTrigger(false); another
            // refused -- (lane aibody18) the player's sightings' are run at their ShareTarget (Live::navy_choose_run); what
            // is left here came from another SetTarget (EnemyCallout's share) and its func_00565D30 draws would land late; none: false
            for (c, range) in std::mem::take(&mut live.navy_choose) {
                let r = (|| -> Result<(), String> {
                    let x = self.followers.iter_mut().find(|x| x.idx == c && x.refused.is_none()).ok_or("ChooseWeapon: the Navy SEAL's body (its kit) not made")?;
                    let kit = &mut x.play.player.body.kit;
                    let mut items = Vec::with_capacity(kit.weapons.len());
                    for (n, w) in kit.weapons.iter().enumerate() {
                        items.push(match w {
                            Some(w) if !w.known => return Err(format!("ChooseWeapon: item {} not in the weapon list (its m_ai_params)", w.id)),
                            Some(w) => Some((w.id, w.max_fire_mode, w.ai_accuracy(range, false), kit.item_has_ammo(n), w.sound_radius)),
                            None => None,
                        });
                    }
                    match sim::sreload::choose_weapon_hint(&items, 1) {
                        Some(b) if b as i32 != kit.selected => {
                            // (lane aibody17) the change itself is written (`tlist::ai_change_item`, AttackTick's), but
                            // func_00565D30 after it draws on the game's stream (RollTime x2 at least, the target valid) and
                            // this choice is queued past the sensing pass: its draws would land out of the game's order
                            Err(format!("ChooseWeapon: item {b} over the one in hand -- func_00565D30's draws at SetTarget (inside the sensing pass) not placed: the choice is queued after it"))
                        }
                        Some(_) => {
                            kit.set_trigger(false);
                            live.choose_counts[0] += 1;
                            Ok(())
                        }
                        None => {
                            live.choose_counts[1] += 1;
                            Ok(())
                        }
                    }
                })();
                if let Err(e) = r {
                    eprintln!("[ab16] census {c}: a Navy SEAL's SetTarget refused: {e}");
                    live.sight_lost.entry(c).or_insert(format!("a Navy SEAL's SetTarget: {e}"));
                }
            }
            }
            // (lane aibody8) EnemyCallout's share is applied at the call (Live::share_target); `told` kept for the bench
            pushes_out = (std::mem::take(&mut live.target_pushes), live.frames as u32);
            reloads_out = std::mem::take(&mut live.reload_pushes);
            let rnd = rnd.into_inner();
            aws_out = Some((aws, rnd, std::mem::take(&mut heard)));
        }
        // (lane aibody4) the alertness the reactions left and the rand after their draws, written back
        if let Some((aws, rnd, heard)) = aws_out {
            if let Some(r) = rnd {
                *rand = r;
            }
            {
                let f = &mut *fm;
                // (lane aibody14) the controllers the EventTicks worked on (their alertness the pass's, put back below)
                for (j, c) in heard {
                    if let Some(slot) = f.ctls.get_mut(j) {
                        *slot = Some(c);
                    }
                }
                for (j, a) in aws {
                    if let Some(Some(k)) = f.ctls.get_mut(j) {
                        k.aware = a;
                    }
                }
                // (lane aibody15) what the shot-at states' Ticks asked of the bodies and the hearing: the sound 72's voice
                // (CreateAiEvent's rate test on m_event_time[AIE_VOICE], at m_posW), the spray, the own event 10
                if let Some(live) = self.tlive.as_mut() {
                    for (j, x) in std::mem::take(&mut f.shotat_fx) {
                        let pos = f.follow.bodies.get(&j).map(|b| b.pos);
                        match x {
                            client::mzfree::ShotFx::Voice => {
                                if let Some(pos) = pos {
                                    let last = live.voice_time.get(&j).copied().unwrap_or(0.0);
                                    if clock0 - last > 0.0 {
                                        live.voice_time.insert(j, clock0);
                                        live.voices.push((j, pos, sim::aievent::AIE_UNKNOWN));
                                    }
                                }
                            }
                            client::mzfree::ShotFx::Event10(p) => live.ai_events.push((j, sim::aievent::AIE_ALARM, 3.0, p)),
                        }
                    }
                }
                // (lane aibody15) SensorTick's m_targetThreat.m_goal on the controllers (lost for good once not computed)
                if let Some(live) = self.tlive.as_mut() {
                    for (j, g) in std::mem::take(&mut live.threat_goal) {
                        if let Some(Some(k)) = f.ctls.get_mut(j) {
                            match g {
                                Ok(g) => {
                                    if let Some(t) = k.target_threat.as_mut() {
                                        t.goal = g;
                                    }
                                }
                                Err(e) => {
                                    if k.target_threat.is_some() {
                                        eprintln!("[ab15] census {j}: m_targetThreat's goal not computed: {e}");
                                    }
                                    k.target_threat = None;
                                }
                            }
                        }
                    }
                }
                // (lane ai22) AttackTick's TARGET pushes on the controllers (before the goal its cone wrote after them)
                // (lane ai24) and the PURSUE pushes
                for &(j, target) in &pushes_out.0 {
                    let name = f.seals.get(j).map_or(String::new(), |s| String::from_utf8_lossy(&s.name).into_owned());
                    let what = if target { "TARGET" } else { "PURSUE" };
                    match if target { f.target_push(j) } else { f.pursue_push(j) } {
                        Ok(p) => eprintln!("[ai22] {name}: frame {}: PushAiState({what}) {}", pushes_out.1, if p { "pushed" } else { "not pushed" }),
                        Err(e) => eprintln!("[ai22] {name}: frame {}: PushAiState({what}) refused: {e}", pushes_out.1),
                    }
                }
                // (lane n50) the RELOAD pushes after the goals AttackTick left: the push is AttackTick's last word on the
                // goal (func_00565B80's ClearGoal(GOAL_SHOOT) after it finds nothing of that kind), so its SIGNAL_0
                // ClearGoal stands -- written back after it, the turn's kind-1 look goal survived the push and the reload
                // crept on it (cb-die-1 1631: Road1 turned and stepped; the record's `t` line `gl 0 0 0`, CreepTick's
                // StopThrottles). Control N50_RELOAD_GOAL_LATE=1: the goals after the pushes (the old order)
                let late = std::env::var_os("N50_RELOAD_GOAL_LATE").is_some();
                if late {
                    for &j in &reloads_out {
                        let name = f.seals.get(j).map_or(String::new(), |s| String::from_utf8_lossy(&s.name).into_owned());
                        match f.reload_push(j) {
                            Ok(p) => eprintln!("[ab12] {name}: frame {}: PushAiState(RELOAD) {}", pushes_out.1, if p { "pushed" } else { "not pushed" }),
                            Err(e) => eprintln!("[ab12] {name}: frame {}: PushAiState(RELOAD) refused: {e}", pushes_out.1),
                        }
                    }
                }
                for (j, g) in goals_out {
                    if let Some(Some(k)) = f.ctls.get_mut(j) {
                        k.goal = g;
                    }
                }
                // (lane aibody12) AttackTick's RELOAD pushes
                if !late {
                    for &j in &reloads_out {
                        let name = f.seals.get(j).map_or(String::new(), |s| String::from_utf8_lossy(&s.name).into_owned());
                        match f.reload_push(j) {
                            Ok(p) => eprintln!("[ab12] {name}: frame {}: PushAiState(RELOAD) {}", pushes_out.1, if p { "pushed" } else { "not pushed" }),
                            Err(e) => eprintln!("[ab12] {name}: frame {}: PushAiState(RELOAD) refused: {e}", pushes_out.1),
                        }
                    }
                }
            }
        }
        Some(())
    }

    /// The followers' tunings (OVL2) handed to the walk's AI and their bodies made (`followers_start`).
    pub(crate) fn followers_setup(&mut self) {
        let k = (|| {
            Some(client::mzfree::Ai9Consts {
                steps: sim::followtick::StepConsts::new(&self.ovl.zsealetc)?,
                plan: sim::aipath::Consts::new(&self.ovl.zsealetc)?,
                ai: sim::ai::Consts::new(&self.ovl.zsealetc)?,
                follow: sim::follow::Consts::new(&self.ovl.zsealetc)?,
                ladder_anims: sim::ai::Brain::ladder_anims(&self.ovl.ftscore)?,
                hide: sim::hide::Consts::new(&self.ovl.zsealetc)?,
                tick: sim::tick::TickConsts::new(&self.ovl.zsealetc)?,
                alert: sim::alert::Consts::new(&self.ovl.zsealetc)?,
            })
        })();
        let Some(k) = k else {
            eprintln!("[ai9] the followers' tunings (OVL2) not read: they stand");
            return;
        };
        let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) else {
            eprintln!("[ai9] no free walk: the followers stand");
            return;
        };
        f.follow.ai9 = Some(k);
        // (lane ai27) the rush's globals: InitAi's count 0 and limit 4, data_00651018, the flip's bss
        f.follow.rush_g = sim::rush::Globals::new(&self.ovl.zsealetc);
        let db = crate::map_name(&self.maps[self.map]).to_ascii_lowercase();
        self.followers_start(&db);
    }

    /// Each awake Navy AI SEAL of the census (team bit 2) made a body to drive: its type's SEAL made and bound as
    /// the player's is, its kit as made, `Player::created` at its node's place, no aim (no camera casts for it).
    pub(crate) fn followers_start(&mut self, db: &str) {
        let Some(free) = self.mz.as_ref().and_then(|m| m.free.as_ref()) else { return };
        // (lane aibody) every AI SEAL a body to drive
        // each Navy AI SEAL's world child: its own, else the made SEAL of that name
        let named = |n: &[u8]| -> Option<usize> {
            let ch = self.chars.as_ref()?;
            let w = self.world.as_ref()?;
            ch.seals.iter().map(|s| s.0.child).find(|&c| w.tree.children.get(c).is_some_and(|x| x.name == n))
        };
        let cands: Vec<(usize, Vec<u8>, usize)> = free
            .seals
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.player)
            .filter_map(|(i, s)| Some((i, s.name.clone(), s.child.or_else(|| named(&s.name))?)))
            .collect();
        eprintln!("[ai9] {} Navy AI SEALs with a body to follow", cands.len());
        for (idx, name, child) in cands {
            let enemy = free_team(self, idx) & 2 == 0;
            let r = self.follower_make(db, child, enemy);
            let nm = String::from_utf8_lossy(&name).into_owned();
            match r {
                Ok(mut play) => {
                    eprintln!("[ai9] {nm}: its body made {} (census {idx}, child {child})", if enemy { "to drive (an enemy: lane aibody)" } else { "to follow" });
                    // (lane ai28) an enemy's m_look as CZSealBody's constructor makes it (CLook::CLook: straight ahead, done)
                    // -- its controller's ScanTick writes it from here on (lane aibody18: a Navy SEAL's too -- its controller
                    // is CSealCtrlAi, its Tick's ScanTick the same)
                    play.player.ai_look = Some(sim::pose::LookState::new());
                    if let Some(b) = self.ai_bodies.as_mut() {
                        b.seals.retain(|s| s.child != child);
                    }
                    self.followers.push(Follower { idx, name: nm, play, refused: None, script_m78: None, enemy, take_sets: None, pre_turn: false });
                }
                Err(e) => eprintln!("[ai9] {nm}: its follower body refused: {e}"),
            }
        }
    }

    /// `enemy`: the SEAL is off the player's team (`m_team & 2` clear) -- InitAiBrain's SetupBinocular puts the
    /// binoculars in its kit (`sim::aipose::setup_binocular`; the Informant's start: item 2, its rifle part as gear).
    fn follower_make(&mut self, db: &str, child: usize, enemy: bool) -> Result<crate::play::Play, String> {
        let wz = gamez::zar::Zar::open(&self.files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
        let wl = ui::equip::Weapons::read(&gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?);
        let model = |id: u8| wl.list.iter().find(|w| w.id == id).map(|w| w.model.clone());
        let gear = gamez::chars::read_rdr(&mut self.files, b"character.rdr")
            .map(|r| sim::pose::gear_of(&gamez::chars::Characters::open(&r, &mut gamez::chars::BodyIds::default())))
            .unwrap_or([None; 3]);
        let ch = self.chars.as_mut().ok_or("no characters")?;
        let k = ch.seals.iter().position(|(p, _, _)| p.child == child).ok_or("its SEAL not made")?;
        let ty = ch.seals[k].0.seal.ty;
        let world = self.world.as_mut().ok_or("no world")?;
        let node = world.tree.children[child].matrix();
        let name = world.tree.children[child].name.clone();
        let mut made = ch.cast.make(&mut self.engine.assets, world, ty, &name, gamez::chars::Control::Ai, &gamez::chars::IDENTITY).ok_or("not made")?;
        if enemy {
            sim::aipose::setup_binocular(&mut made.items);
        }
        let mut bound = made.clone();
        bound.orient_bind(ch.cast.motion.as_ref().ok_or("no motion")?, false).ok_or("the bind")?;
        let kitm: Vec<Option<[f32; 16]>> = made.kit.iter().map(|n| n.as_ref().map(|n| n.matrix())).collect();
        let mut parts = sim::aipose::created_parts(&made, &bound, false);
        sim::aipose::kit_first_frame(&mut parts, &made.items, &kitm, gear)?;
        parts.gear = gear;
        let world = self.world.as_ref().unwrap();
        let kit_ids: Vec<i32> = made.items.iter().map(|&i| i as i32).collect();
        let mut setup = sim::play::Setup::load_created(&mut self.files, &self.ovl, world, &self.engine.assets, db, &parts, &kit_ids, &model)?;
        // the SEAL's own type's first anim set (the player's is UiCharType1's)
        let ch = self.chars.as_ref().unwrap();
        setup.set = setup.sets.find(&ch.cast.chars.types[ty].anim_sets[0]).ok_or("the type's anim set")?;
        setup.kit_weapons = crate::kit_weapons(&self.ovl, &wl);
        // (lane n50) seal_create.cpp's PostCreateSeal: the type's own counts when `m_ammoCount * m_magCount` is not 0
        // (Road1's item 37: 30 a magazine, not zweapon.rdr's 60), else the weapon's capacity and magazines
        let type_counts = std::env::var_os("N50_AMMO_WEAPON").is_none();
        let items: Vec<(sim::kit::KitWeapon, i32, i32)> = made
            .items
            .iter()
            .enumerate()
            .map(|(slot, &id)| {
                let w = setup.kit_weapons.iter().find(|x| x.id == id).copied().ok_or("an item the kit's list lacks")?;
                let e = wl.list.iter().find(|x| x.id == id).ok_or("an item zweapon.rdr lacks")?;
                // (SetupBinocular's SetItem: no SetItemAmmo, no magazine)
                if enemy && id == sim::aipose::EQUIP_BINOCULARS {
                    return Ok((w, 0, 0));
                }
                match made.item_counts.get(slot) {
                    Some(&(ac, mc)) if type_counts && ac * mc != 0 => Ok((w, ac, mc)),
                    _ => Ok((w, e.ammo_capacity, e.num_mags)),
                }
            })
            .collect::<Result<_, &str>>()?;
        let kit = sim::kit::Kit::created(&items, setup.kit_buttons.ok_or("the layout's buttons")?)?;
        let first_frame = made.items.first().map(|&i| if gamez::chars::fire_class(i) == 1 { 1 } else { 2 });
        // (lane aifirst) the body's m_quat is TeleportTo's (LoadVehicle's GetDirQuat), not its node's ToQuat: q and -q
        // differ in bits (25 of cb-shoot-3's 36 AI SEALs at frame 0, 8 of them exactly -q); the node's only when the
        // start was not computed here
        let quat = self.census_quat.get(&name).copied().unwrap_or_else(|| {
            sim::body::Quat::from_matrix(&[[node[0], node[1], node[2]], [node[4], node[5], node[6]], [node[8], node[9], node[10]]]).0
        });
        let pos = [node[12], node[13], node[14]];
        let c = sim::play::Created { parts, place: pos, quat, aim_pitch: None, kit, aim_on: true, first_frame };
        let vu0 = sim::body::Vu0::new(&self.ovl.ftscore).ok_or("the VU0 microcode")?;
        let mut p = crate::play::Play::created(setup, c, child, vu0, None)?;
        // (lane aibody) CZSealBody's IsAi tests (SmoothXZThrottles, CanInterrupt)
        p.player.body.ai = sim::machine::AiCtl(true);
        // (lane aifirst) m_desiredState the body's constructor's stateStand (0): `Player::created`'s crouch (1) is
        // CSealCtrl::OnMissionStart's, the player's controller's -- CSealCtrlAi::OnMissionStart (seal_ai.cpp, OVL2
        // 0x573BD0) binds its anims and begins its tasks, no stance. With 1 every AI crouched on its first tick (st 1,
        // the crouch anim 17) where cb-shoot-3's record stands each in anim 1
        p.player.body.desired_state = 0;
        Ok(p)
    }

    /// Before the AI's frame: each follower's body as the walk's AI reads it (its place, row 2, its states), the
    /// player's state, and the SEALs' cells (the occupied cells).
    /// (lane aifirst) The suspended state's pops made outside the AI's frame (the film's clean-up at the frame's end):
    /// each `Effect::Teleport` taken off its controller and CZSealBody::TeleportTo(const CMatrix *) run on the body now
    /// (with func_00525200's snake points cleared), as `followers_tick` does at the frame's start.
    pub(crate) fn followers_teleports(&mut self) {
        let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) else { return };
        let mut tp: std::collections::BTreeMap<usize, [f32; 16]> = Default::default();
        // (lane ai8) the pop's SIGNAL_3 to the script under it (CAiSScript::OnSignal(3)'s BindAnimSet(m_78)) made at the
        // pop too: corpseC's Informant (SEAL 22) back on its Guard set at 851, its top blend 83 in that frame's S line
        let mut back: std::collections::BTreeSet<usize> = Default::default();
        for (j, c) in f.ctls.iter_mut().enumerate() {
            let Some(c) = c.as_mut() else { continue };
            c.effects.retain(|e| match e {
                sim::aitask::Effect::Teleport(m) => {
                    tp.insert(j, *m);
                    false
                }
                sim::aitask::Effect::ScriptSetBack if tp.contains_key(&j) => {
                    back.insert(j);
                    false
                }
                _ => true,
            });
        }
        for j in tp.keys() {
            if let Some(mf) = f.follow.ai_masters.get_mut(j) {
                mf.snake.clear();
            }
        }
        for x in self.followers.iter_mut().filter(|x| x.refused.is_none()) {
            if let Some(m) = tp.remove(&x.idx) {
                x.play.player.teleport_to(&m);
                self.ab.teleports += 1;
                eprintln!("[ab10] {}: woken (the suspended state's pop, the film's clean-up): TeleportTo {:?}", x.name, &m[12..15]);
            }
            if back.remove(&x.idx) {
                // BindAnimSet(m_78): the set the script kept at its SIGNAL_2 (a dead SEAL's none); the set bound already
                // does nothing (bind_anim_set's first test)
                let to = if x.play.player.body.alive { x.script_m78.take() } else { None };
                x.script_m78 = None;
                if let Some(set) = to.filter(|&s| s != x.play.setup.set) {
                    let cx = x.play.setup.ctx();
                    x.play.player.body.walk_anims = vec![sim::machine::WalkOp::Bind(set, false)];
                    if let Err(e) = sim::play::Player::walk_anims_run(&mut x.play.player.body, &cx) {
                        let e = format!("CAiSScript::OnSignal(3) at the film's clean-up: {e}");
                        eprintln!("[ab] {}: its body refused: {e}", x.name);
                        x.refused = Some(e);
                        continue;
                    }
                    if let Some(s) = x.play.player.body.bound_set.take() {
                        x.play.setup.set = s;
                    }
                    eprintln!("[ab25] {} frame {}: CAiSScript::OnSignal(3) binds set {set} (the film's clean-up)", x.name, x.play.player.frames);
                }
            }
        }
    }

    /// (lane aifirst) Each controller's PreTick answer now: (held by the suspended arm, asleep or dozing or held, dozing
    /// under the suspended state with its controller not refused) -- `Scene::pre_sleep`.
    pub(crate) fn pre_sleep_now(&self) -> (Vec<bool>, Vec<Option<bool>>, Vec<bool>) {
        let Some(f) = self.mz.as_ref().and_then(|m| m.free.as_ref()) else { return Default::default() };
        let held = f.ctls.iter().map(|c| c.as_ref().is_some_and(|c| c.pretick_held(f.ai_enabled))).collect();
        let sleep = f.ctls.iter().map(|c| c.as_ref().map(|c| c.asleep || c.snoozing || c.pretick_held(f.ai_enabled))).collect();
        let suspended = f.ctls.iter().map(|c| c.as_ref().is_some_and(|c| c.snoozing && c.suspended.is_some() && c.refused.is_none())).collect();
        (held, sleep, suspended)
    }

    pub(crate) fn followers_pre(&mut self, play: &crate::play::Play, prow2: [f32; 3]) {
        self.pre_sleep = Some(self.pre_sleep_now());
        let player = &play.player;
        let Some(m) = self.mz.as_mut() else { return };
        let (Some(maps), Some(f)) = (m.aimaps.as_ref(), m.free.as_mut()) else { return };
        f.follow.bodies.clear();
        f.follow.walk_ok.clear();
        f.follow.mtw.clear();
        // (lane n50) the occupied cells as UpdateAiMapLoc leaves them: a driven body's from its live place below (its census
        // place is the spawn's: Road3's spawn cell stayed taken after it walked off, and Road4's smoothing at cb-shoot-5 1535
        // kept a point the game drops), none for a dead one (CZSealBody::OnDeath's SetOccupied(m_mapLocValid, invalid));
        // the others' census places. Control N50_OCC_SPAWN=1 (delete at merge): every census place, the dead included
        let occ_old = std::env::var_os("N50_OCC_SPAWN").is_some();
        let driven: std::collections::BTreeSet<usize> = if occ_old { Default::default() } else { self.followers.iter().filter(|x| x.refused.is_none()).map(|x| x.idx).collect() };
        let mut occ: Vec<sim::aimap::Loc> =
            f.seals.iter().enumerate().filter(|(j, s)| !s.player && !driven.contains(j)).filter_map(|(_, s)| maps.location(s.pos)).collect();
        occ.extend(maps.location(player.pos));
        for fl in self.followers.iter_mut().filter(|x| x.refused.is_none()) {
            // (lane aibody6) func_0057D710's lookups on this body as it stands for the AI's frame: its controller draws a
            // take's weighted picks from the game's stream at the call (`Ctl::draw_takes`)
            let sets = fl.take_sets.get_or_insert_with(|| std::sync::Arc::new(fl.play.setup.sets.clone())).clone();
            let reps: Vec<i32> = fl.play.player.body.stack.blends.iter().rev().filter_map(|b| b.anims.first().map(|a| a.id as i32)).collect();
            if let Some(Some(c)) = f.ctls.get_mut(fl.idx) {
                c.take_plan = Some(sim::aitask::TakePlan::of(sets, fl.play.setup.set, reps));
            }
            let fl = &*fl;
            let p = &fl.play.player;
            let m = p.node_matrix();
            let top = p.body.stack.top().map_or((0, -1), |t| (t.state as i32, t.anim_type as i32));
            // (lane aibody9) the node's world matrix: CAiSSuspended::OnSignal(0)'s BuildMTW (lane aibody10: the product
            // with the world's unit, whose +0s the woken SEAL's ToQuat reads)
            f.follow.mtw.insert(fl.idx, sim::play::build_mtw_world(&m));
            f.follow.bodies.insert(
                fl.idx,
                sim::followai::Body { pos: p.pos, vel: p.vel_w, row2: [m[8], m[9], m[10]], state: p.body.stack.state as i32, top_state: top.0, top_anim: top.1, desired_stance: Some(p.body.desired_stance) },
            );
            // (lane aibody20) the slot's part by id, as AimWeapon reads it (a nodeless part is still a part)
            let gear = match p.body.item {
                1 => p.ps.parts.part(sim::pose::N - 4).is_some(),
                2 => p.ps.parts.part(sim::pose::N - 3).is_some(),
                4 => false,
                _ => true,
            };
            if gear {
                f.follow.walk_ok.insert(fl.idx);
            }
            if occ_old || p.body.alive {
                occ.extend(maps.location(p.pos));
            }
            // (lane aibody16) row 0, m_state, m_inside; UpdateAiMapLoc's m_mapLocValid (a traversable cell found)
            f.follow.ai_more.insert(fl.idx, ([m[0], m[1], m[2]], p.body.stack.state as i32, p.inside));
            if let Some(l) = maps.location(p.pos)
                && maps.map(l.map).and_then(|x| x.cell(l)).is_some_and(sim::aimap::Map::traversable)
            {
                f.follow.ai_valid.insert(fl.idx, l);
            }
        }
        let live: std::collections::BTreeSet<usize> = self.followers.iter().filter(|x| x.refused.is_none()).map(|x| x.idx).collect();
        f.follow.ai_more.retain(|k, _| live.contains(k));
        f.follow.ai_valid.retain(|k, _| live.contains(k));
        // (lane n50) the last frame's cells kept for the planner's task (it ran at that frame's end)
        f.follow.occupied_plan = Some(std::mem::replace(&mut f.follow.occupied, occ));
        f.follow.master_body = Some(master_body(play));
        // lane aigoto2: every AI body's the same words (an AI master's, read by its followers)
        f.follow.ai_body.clear();
        for fl in self.followers.iter().filter(|x| x.refused.is_none()) {
            f.follow.ai_body.insert(fl.idx, master_body(&fl.play));
        }
        let _ = prow2;
    }

    /// (lane ai21) Each enemy body's kit pulls of this frame (CZKit::Tick's HandleFireWeapon in its tick: `shots`
    /// counted) turned into rounds -- the AI's fire frame (`tlist::Live::ai_rounds`) on the mission's stream -- and
    /// queued through [`crate::combat::Combat::queue_round`] (cast next frame, as the player's): [`Self::follower_rounds`]
    /// for each, after every body's Tick.
    pub(crate) fn followers_rounds(&mut self, pos0: &[(usize, [f32; 3])]) {
        let n44 = self.rounds_n44();
        let (Some(live), Some(cb), Some(mz)) = (self.tlive.as_mut(), self.combat.as_mut(), self.mz.as_mut()) else { return };
        for x in self.followers.iter_mut() {
            let at = pos0.iter().find(|p| p.0 == x.idx).map(|p| p.1);
            Self::follower_rounds(live, cb, mz, n44, x, at);
        }
    }

    /// CAiTarget's constructor's m_44: ceil(data_006510F0 * data_0064FE60[data_0066AFD8][2])
    fn rounds_n44(&self) -> Option<i32> {
        let c = self.mz.as_ref()?.free.as_ref()?.ai_consts.as_ref()?;
        let k = f32::from_le_bytes(self.ovl.zsealetc.at(0x0065_10F0, 4)?.try_into().ok()?);
        Some((k * c.difficulty_table?[c.difficulty as usize][2]).ceil() as i32)
    }

    /// One follower's pulls turned into rounds (its kit's shots since the last call): the aim (PerturbAimVector), the
    /// rounds queued, Fire's fire anim. (lane n50, WIP 37) The aim's draws are the ones the body's Tick took at the pull
    /// (`sim::play::Player::fire_marks`): CZKit::Fire is inside the shooter's CZSealBody::Tick, before what that Tick draws
    /// after it -- corpseC 1549: Road1's two `81fcbe4`, then its own HandleBloodDrip's three (the player hit it at 1548).
    /// Drawn here, the aim took the drip's values and Road1's round landed by the player (land112, 949, 1648) where the
    /// record's flew on to land116: its bullet_hit_grass made 43 draws over the record's at 1553.
    fn follower_rounds(live: &mut crate::tlist::Live, cb: &mut crate::combat::Combat, mz: &mut client::mzanim::Mission, n44: Option<i32>, x: &mut Follower, at0: Option<[f32; 3]>) {
        // (lane n50) a Navy SEAL's pulls too (its AttackTick fires as an enemy's: cb-shoot-5's bravo1 at 1576, its round
        // in Road1 at 1577) -- control N50_NAVY_NO_FIRE=1 (delete at merge): the enemies' alone
        let navy_fire = std::env::var_os("N50_NAVY_NO_FIRE").is_none();
        if !(x.refused.is_none() && (x.enemy || navy_fire)) {
            return;
        }
        let Some(a) = live.attack.get_mut(&x.idx) else { return };
        let kit = &x.play.player.body.kit;
        let n = kit.shots.saturating_sub(a.last_shots);
        a.last_shots = kit.shots;
        if n == 0 {
            return;
        }
        let Some(w) = kit.cur() else { return };
        let per = kit.shot.unwrap_or(1).max(0) as u32;
        let r = match n44 {
            None => Err("CAiTarget's m_44 (data_006510F0, the difficulty row) not read".to_string()),
            Some(n44) => {
                // (lane n50) InitAiBrain's Navy arm: m_6c0 = 0 -- the own target's m_44 (control N50_N44_CTOR=1)
                let navy = mz.free.as_ref().and_then(|f| f.seals.get(x.idx)).is_some_and(|s| client::mzfree::loaded_team(s) & 2 != 0);
                let n44 = if navy && std::env::var_os("N50_N44_CTOR").is_none() { 0 } else { n44 };
                // control N50_FP_POST=1 (delete at merge): the place after the move, as before
                let at = if std::env::var_os("N50_FP_POST").is_some() { None } else { at0 };
                // (lane n50) the pulls' aim draws taken at the kit's pull inside the Tick (`Player::fire_marks`):
                // drawn from the stream as it stood there; none kept, the stream now (control N50_AIM_AFTER=1)
                let marks = std::mem::take(&mut x.play.player.fire_marks);
                if marks.is_empty() {
                    live.ai_rounds(x.idx, &mut x.play, n * per, n44, at, &mut || mz.draw())
                } else {
                    let mut it = marks.into_iter().filter(|m| m.1 > 0);
                    let mut cur = it.next();
                    let mut over = 0u32;
                    let r = live.ai_rounds(x.idx, &mut x.play, n * per, n44, at, &mut || match cur.as_mut() {
                        Some((g, left)) => {
                            let v = g.rand();
                            *left -= 1;
                            if *left == 0 {
                                cur = it.next();
                            }
                            v
                        }
                        None => {
                            over += 1;
                            0
                        }
                    });
                    let short = cur.map_or(0, |c| c.1) + it.map(|m| m.1).sum::<u32>();
                    if over > 0 || short > 0 {
                        Err(format!("the pulls' aim draws: {over} more than the Tick took, {short} taken and not drawn (sim::aifire::AimCount)"))
                    } else {
                        r
                    }
                }
            }
        };
        match r {
            Ok(rounds) => {
                let id = live.seal_id(x.idx);
                let vel = x.play.player.vel_w;
                for (from, dir) in rounds {
                    eprintln!("[ai21] frame {}: {} fires item {} from {:?} dir {:?}", live.frames, x.name, w.id, from, dir);
                    cb.queue_round(id, x.idx, w.id, w.id_type, from, dir, vel);
                }
                // (lane n48) Fire's fire anim after the projectile
                cb.ai_fire_anim(x.idx, w.id, &x.play.player, n as u32, mz);
            }
            Err(e) => eprintln!("[ai21] {}: its pull not turned into a round: {e}", x.name),
        }
    }

    /// After the AI's frame: each follower's body ticked on its controller's throttles and stance, then posed.
    pub(crate) fn followers_tick(&mut self) {
        // (lane n50) each AI's aim draw count for a pull in its Tick (`Player::ai_aim`); control N50_AIM_AFTER=1: none, the
        // rounds draw after every body as before (delete at merge)
        let aim_after = std::env::var("N50_AIM_AFTER").is_ok_and(|v| v == "1");
        let n44 = self.rounds_n44();
        let navy_fire = std::env::var_os("N50_NAVY_NO_FIRE").is_none();
        // (lane n50, WIP 53) each follower's PrePostTick draws (the pulls' aim, HandleBloodDrip) taken by the caller's
        // pass in the entity list's order (main.rs, after followers_tick); control N50_PPT_INLINE=1: in its tick, as before
        let ppt_later = std::env::var_os("N50_PPT_INLINE").is_none();
        for x in self.followers.iter_mut() {
            x.play.player.fire_marks.clear();
            x.play.player.aim_due.clear();
            x.play.player.ai_aim = None;
            x.play.player.aim_later = ppt_later;
            x.play.player.blood_later = ppt_later;
            if aim_after || !(x.enemy || navy_fire) {
                continue;
            }
            let (Some(live), Some(n44)) = (self.tlive.as_ref(), n44) else { continue };
            let navy = self.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.get(x.idx)).is_some_and(|s| client::mzfree::loaded_team(s) & 2 != 0);
            let n44 = if navy && std::env::var_os("N50_N44_CTOR").is_none() { 0 } else { n44 };
            if live.attack.contains_key(&x.idx) {
                x.play.player.ai_aim = live.aim_count(x.idx, n44);
            }
        }
        let outs = self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| (f.follow.outs.clone(), f.ctls.iter().map(|c| c.as_ref().and_then(|c| c.refused.clone())).collect::<Vec<_>>()));
        let Some((outs, refused)) = outs else { return };
        // (lane aifirst) the controllers' PreTick answers as the frame's PreTickAll saw them (`followers_pre`, before the
        // walk): the walk's SLEEP (Bridge1_start's ai::SLEEP at frame 0) does not stop this frame's Tick -- m_doPostTick
        // was PreTick's. Taken: a frame with no walk before it computes them now
        let pre = self.pre_sleep.take().unwrap_or_else(|| self.pre_sleep_now());
        // (lane aibody9) the SEALs dozing under the suspended state, their controllers not refused
        let suspended: Vec<bool> = pre.2;
        // lane aigoto2: a follower behind an AI master: its start (m_76), step and the master's snake (points, on)
        let fol: std::collections::BTreeMap<usize, String> = self.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(std::collections::BTreeMap::new(), |f| {
            f.ctls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let m = c.as_ref()?.follow_master?;
                    let fo = f.follow.followers.get(&i)?;
                    let mf = f.follow.ai_masters.get(&m)?;
                    Some((i, format!(" follow m76 {} step {} goal {:x} master {m} snake {} on {}", fo.st.m76, fo.st.step, fo.st.goal_loc, mf.snake.points.len(), mf.snake_on)))
                })
                .collect()
        });
        // (lane aibody) each SEAL's sleep bits (8, 9), its LOD flags, the enemies' drives (consumed)
        let (held, sleep) = (pre.0, pre.1);
        // (lane rand1) CSealCtrlAi::Tick (ScanTick's draw) runs on the frame's m_doPostTick -- PreTick's answer, not the
        // walk's SLEEP after it: frame 0's Tick scans every AI (cb-die-1: 36 ScanTick draws, ours 10)
        let scan_sleep = sleep.clone();
        let lod: std::collections::HashMap<usize, Result<sim::aipose::Lod, String>> = self.followers.iter().map(|x| (x.idx, self.lod_of(x.idx))).collect();
        let steps: std::collections::HashMap<usize, Option<bool>> = self.followers.iter().map(|x| (x.idx, self.lod_steps(x.idx))).collect();
        // (lane aiframe1) the outs this frame's walk dropped after the controllers' PreTick (`Scene::walk_stopped`)
        let stopped = std::mem::take(&mut self.walk_stopped);
        // (lane ai5) the effects each controller left for its body (`drain_fx`): its StateTick's were taken at its AI's turn
        // (`Scene::body_turn`, before its body's PreTick half); what is left here is the walk's (after every PreTick)
        let mut fxs: std::collections::HashMap<usize, BodyFx> = Default::default();
        // (lane ai4) the takes CSealCtrlAi::Tick's band asked: drawn and taken in the body's Tick, after its ScanTick
        let mut tick_takes: std::collections::HashMap<usize, Vec<i32>> = Default::default();
        let mut top_reads = self.mz.as_mut().and_then(|m| m.free.as_mut()).map(|f| std::mem::take(&mut f.follow.top_reads)).unwrap_or_default();
        // (lane aibody15) the AI anim word's constants (data_0064FE50, the bands) and the game clock (theMission's m_timer)
        let hk = sim::hold::Consts::new(&self.ovl.zsealetc);
        let clock = self.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(0.0, |f| f.follow.clock);
        if let Some(f) = self.mz.as_mut().and_then(|m| m.free.as_mut()) {
            for j in 0..f.ctls.len() {
                if let Some((bf, tt)) = drain_fx(f, j, false) {
                    if !tt.is_empty() {
                        tick_takes.insert(j, tt);
                    }
                    fxs.insert(j, bf);
                }
            }
        }
        let Some(w) = self.world.as_ref() else { return };
        let pad = crate::play::Pad { down: [false; 16], raw: [0x80; 4], pressure: 0.0 };
        let mut fl = std::mem::take(&mut self.followers);
        if let Some(b) = self.ai_bodies.as_mut() {
            b.seals.retain(|s| !fl.iter().any(|x| x.play.child == s.child));
        }
        // (lane ai13) each follower's tick parked at CollidePlayers (step_with's hook), then the collides, then each
        // finished (resume): every SEAL's entity_tick before any entity_preposttick
        let mut parked = vec![];
        // (lane ai2) entity_pre_tick (1.0) runs every SEAL's CZSealBody::PreTick -- its controller's PreTick, then the
        // body's stance and pushes (PickVariant's draws) -- before any entity_tick (4.6). (lane ai5) Each body's PreTick
        // half runs at its AI's turn in the walk's ai_tick (`Scene::body_turn`), its picks on the stream there; then
        // every Tick half in turn (the scan at its head). No slots (no AI tick this frame): as before.
        let slots = self.mz.as_mut().and_then(|m| m.ai_slots.take());
        let mut pre_parked: Vec<usize> = vec![];
        for (n, x) in fl.iter_mut().enumerate().filter(|(_, x)| x.refused.is_none()) {
            // (lane ai5) a body whose PreTick half ran at its AI's turn in the walk's ai_tick (`Scene::body_turn`): only
            // the walk's effects here (after its PreTick: the game's order), then its Tick half below
            let turn = std::mem::take(&mut x.pre_turn);
            let mut bf = fxs.remove(&x.idx).unwrap_or_default();
            bf.top = top_reads.remove(&x.idx);
            let (held_now, sleep_now) = (held.get(x.idx).copied().unwrap_or(false), sleep.get(x.idx).copied().flatten());
            let mut mz = self.mz.take();
            let thr_held = match mz.as_mut().and_then(|m| m.free.as_mut().map(|f| (f, &mut m.ps.rand))) {
                Some((f, r)) => Self::body_fx(&mut body_cx!(self), x, bf, !turn, hk.as_ref(), clock, held_now, sleep_now, f, &mut || r.next()),
                None => false,
            };
            self.mz = mz;
            if x.refused.is_some() {
                continue;
            }
            if turn {
                if x.play.parked_pre.is_some() {
                    // (lane aiframe1) the walk stopped its controller after its PreTick took the throttles
                    if !outs.contains_key(&x.idx) && stopped.contains_key(&x.idx) {
                        x.play.stop_parked();
                    }
                    pre_parked.push(n);
                }
                continue;
            }
            let pi = PreIn {
                sleep: sleep_now,
                lod: lod.get(&x.idx).cloned(),
                steps: steps.get(&x.idx).copied().flatten(),
                out: outs.get(&x.idx),
                stopped: stopped.get(&x.idx),
                dozing: suspended.get(x.idx).copied().unwrap_or(false),
                fol: fol.get(&x.idx).map(|s| s.as_str()),
                refused: refused.get(x.idx).and_then(|e| e.as_ref()),
            };
            let rp = match self.mz.as_ref().and_then(|m| m.free.as_ref().map(|f| (m.aimaps.as_ref(), f))) {
                Some((maps, f)) => repel_in(maps, f, x.idx, x.play.player.pos, x.play.player.body.alive, sim::ai::Brain::repel(&self.ovl.zsealetc)),
                None => Ok(None),
            };
            match rp {
                Ok(r) => x.play.ai_repel = r,
                Err(e) => {
                    eprintln!("[ab] {}: its body refused: {e}", x.name);
                    x.refused = Some(e);
                    continue;
                }
            }
            if !Self::body_pre_in(&mut body_cx!(self), x, thr_held, pi) {
                continue;
            }
            // (lane ai2) CZSealBody::Tick's ctrl->Tick (CSealCtrlAi::Tick's ScanTick) at the tick's head, before the move:
            // the body's quaternion and node as the last frame left them (the record's `sc` q is the last frame's S
            // quat; run after every body's tick, SEALs 7/9/23's scans saw the turn a frame early: their draws at 38, 41, ..)
            if slots.is_some() {
                // (lane ai5) a body not met at an AI's turn: its PreTick half on the stream as the walk left it
                shared_rand_in(&self.mz, &mut x.play);
                x.play.split_pre = true;
                x.play.step_with(&pad, 1.0 / 60.0, w, &self.engine.assets, None, &mut |_, _, _| Ok(true));
                x.play.split_pre = false;
                shared_rand_out(&mut self.mz, &x.play);
                pre_parked.push(n);
                continue;
            }
            Self::scan_tick(&mut self.mz, if self.replay_dt { self.sn4_dt } else { 1.0f32 / 60.0 }, x, &scan_sleep);
            if let Some(ws) = tick_takes.remove(&x.idx) {
                Self::tick_take(&mut self.mz, &mut self.ab, x, &ws);
                if x.refused.is_some() {
                    continue;
                }
            }
            Self::shotat_late(&mut self.mz, x);
            shared_rand_in(&self.mz, &mut x.play);
            x.play.step_with(&pad, 1.0 / 60.0, w, &self.engine.assets, None, &mut |_, _, _| Ok(true));
            shared_rand_out(&mut self.mz, &x.play);
            Self::after_step(&mut self.ab, x, &mut parked, n);
        }
        if slots.is_some() {
            // (lane ai5) every PreTick half run (at its AI's turn or above): each Tick half in the followers' order
            for &n in &pre_parked {
                let x = &mut fl[n];
                Self::scan_tick(&mut self.mz, if self.replay_dt { self.sn4_dt } else { 1.0f32 / 60.0 }, x, &scan_sleep);
                if let Some(ws) = tick_takes.remove(&x.idx) {
                    Self::tick_take(&mut self.mz, &mut self.ab, x, &ws);
                }
                if x.refused.is_some() {
                    continue;
                }
                Self::shotat_late(&mut self.mz, x);
                shared_rand_in(&self.mz, &mut x.play);
                x.play.resume_pre(w, &self.engine.assets, None, &mut |_, _, _| Ok(true));
                shared_rand_out(&mut self.mz, &x.play);
                Self::after_step(&mut self.ab, x, &mut parked, n);
            }
        }
        // the targets: the player as its collide saw it (else now), the followers at their split, the others now
        let k = self.collide.k;
        let mut seen: Vec<crate::collide::Seen> = self.collide.now.clone().unwrap_or_default();
        if let Some((_, _, ps)) = &self.collide.player {
            if let Some(s) = seen.iter_mut().find(|s| s.id == ps.id) {
                *s = *ps;
            }
        }
        for &n in &parked {
            let x = &mut fl[n];
            let id = x.idx as u32 + 1;
            let o = x.play.player.collide_other(true);
            if let Some(s) = seen.iter_mut().find(|s| s.id == id) {
                *s = crate::collide::Seen { id, pos: o.pos, state: o.state, weight: Some(o.weight), ai: true, alive: x.play.player.body.alive, reach: s.reach };
            }
        }
        let last = self.collide.last.clone();
        let mut raises: Vec<(u32, u32)> = vec![];
        // (lane n50) each parked SEAL's place in fl and how many raises were made up to the end of its PrePostTick: its
        // repel's raise (func_00558030) goes after those and before the later SEALs' (the control: every repel after
        // every raise, the gate the frame start's)
        let gate_in_order = std::env::var_os("N81_REPEL_GATE_EARLY").is_none();
        let mut repel_marks: Vec<(usize, usize)> = vec![];
        // the player's own (its tick ran before the walk): its alerts, and its answer asked again on the followers
        // as their Ticks left them
        if let (Some((me, o, _)), Some(k)) = (self.collide.player.take(), k) {
            if let Some(o) = &o {
                self.collide.counts.calls += 1;
                self.collide.counts.moved += o.moved as usize;
                raises.extend(o.alerts.iter().copied());
                let po = self.live_order(me.id as usize - 1).ok();
                let again = crate::collide::collide_one(&me, &seen, k.meet, po.as_deref());
                let bits = |v: [f32; 3]| v.map(f32::to_bits);
                if !again.as_ref().is_ok_and(|a| bits(a.f44) == bits(o.f44) && a.alerts == o.alerts && a.alt_chars == o.alt_chars) {
                    self.collide.counts.player_stale += 1;
                    eprintln!("[ai13] the player's CollidePlayers read a follower's state or weight before its Tick: asked again {again:?}, taken {o:?}");
                }
            }
        }
        for &n in &parked {
            let x = &mut fl[n];
            let id = x.idx as u32 + 1;
            let mut counts = std::mem::take(&mut self.collide.counts);
            let cs = &self.collide;
            // (lane sense4) its live target list: this frame's order, and the last frame's distances for SensorPreTick
            let order = self.live_order(x.idx).ok();
            let last_list = self.tlive.as_ref().and_then(|l| l.last_seals(x.idx).ok());
            let me_idx = x.idx;
            let mzr = self.mz.as_ref();
            let mut hook = |pl: &mut sim::play::Player, cx: &sim::machine::Ctx, m: &mut sim::play::Mid| -> Result<(), &'static str> {
                let Some(k) = k else { return Ok(()) };
                // SensorPreTick's mark, off on a ladder (m_bit13, data_0066B1A8 0)
                let near = match &last_list {
                    // a living SEAL in the list within data_00650A08 by its m_distSq
                    Some(l) => l.iter().any(|&(j, d)| d <= k.sense_sq && seen.iter().find(|s| s.id == j as u32 + 1).is_some_and(|s| s.alive)),
                    None => crate::collide::sensor_check(id, last.as_deref(), k.sense_sq),
                };
                let check = near && !pl.on_ladder(cx)?;
                let me = pl.collide_me(cx, m, id, check, false)?;
                let others: Vec<([f32; 3], f32)> = seen.iter().filter(|s| s.id != id).map(|s| (s.pos, s.reach)).collect();
                let call = me.state != 8 && check && crate::collide::moving(me.f44, k.stop_sq);
                let o = if call { Some(crate::collide::collide_one(&me, &seen, k.meet, order.as_deref())?) } else { None };
                if let Some(o) = &o {
                    counts.calls += 1;
                    counts.moved += o.moved as usize;
                    raises.extend(o.alerts.iter().copied());
                }
                // (lane n50) the repel's gate: this AI's stamp after every raise told to it so far this frame (the
                // player's, earlier SEALs' and its own CollidePlayers'), in order, on a copy -- the record itself takes
                // them after the walk (below), in the same order. sn5-meet6B 3141: SEAL 4's meeting with SEAL 5 put its
                // level 1 back to 0 and the game pushed it 2.39 off the cell's side
                if gate_in_order
                    && let Some((maps, f)) = mzr.and_then(|m| m.aimaps.as_ref().zip(m.free.as_ref()))
                    && let Some(fo) = f.follow.followers.get(&me_idx)
                    && let Some(ak) = f.follow.ai9.as_ref().map(|a| a.alert.clone())
                {
                    let mut a = fo.alert.clone();
                    for &(told, met) in raises.iter().filter(|r| r.0 == id) {
                        let Some(at) = seen.iter().find(|s| s.id == met) else { continue };
                        let Some(loc) = maps.location(at.pos) else { continue };
                        let _ = a.seal(Some(6), told, met, loc.word(), k.amount, false, None, f.follow.clock, &ak);
                    }
                    m.repel_bit0 = Some(a.level & 1 != 0);
                }
                pl.collide_apply(m, o.as_ref(), &others);
                // (lane ai14) the bodies near the down probe (as the frame's start left them) posed into its batch
                if m.alt_chars && !m.chars_far
                    && let Some(person) = cs.person
                {
                    let f = sim::play::Player::mid_f44(m);
                    let pc = crate::collide::probe_chars(&cs.bodies, &cs.clean, person, id, pl.pos, (f[0] * f[0] + f[2] * f[2]).sqrt());
                    m.chars_stand = pc.as_ref().map(|p| p.1.clone()).unwrap_or_default();
                    m.chars = pc.map(|p| p.0);
                    counts.probe_chars += 1;
                }
                Ok(())
            };
            shared_rand_in(&self.mz, &mut x.play);
            x.play.resume(w, &self.engine.assets, None, &mut hook);
            repel_marks.push((n, raises.len()));
            shared_rand_out(&mut self.mz, &x.play);
            // (lane n48) the sightings' func_00605770 order anims (OnSetTargetVisible from the rays' answers): pushed after
            // the body's Tick -- cb-shoot-3's SEAL 6 at 1443 has anim 353 at weight 0 and the old walk's velocity there
            let late: Vec<(usize, Option<i32>, i32)> = self.tlive.as_mut().map_or(vec![], |l| {
                let (mine, rest) = std::mem::take(&mut l.orders).into_iter().partition(|o| o.0 == x.idx);
                l.orders = rest;
                mine
            });
            if !late.is_empty() && x.play.refused.is_none() {
                let mut mz = self.mz.take();
                if let Some((f, r)) = mz.as_mut().and_then(|m| m.free.as_mut().map(|f| (f, &mut m.ps.rand))) {
                    // (lane n50) func_00609530(0)'s pick drawn here, at the AI's PrePostTick (`tlist::Live::orders`)
                    let bf = BodyFx { orders: late.iter().map(|&(_, d, band)| (Some(d.unwrap_or_else(|| r.next())), 0u8, 2u32, band, 0)).collect(), ..Default::default() };
                    Self::body_fx(&mut body_cx!(self), x, bf, false, hk.as_ref(), clock, false, None, f, &mut || r.next());
                }
                self.mz = mz;
            }
            if let (Some(cb), Some(h)) = (self.combat.as_mut(), x.play.player.body.fall_health) {
                cb.set_victim_health(x.idx, h);
            }
            // (lane pplayer12) a follower's fatal landing: its credit, its kind and its death as the walk's not written
            if std::mem::take(&mut x.play.player.body.fall_death) {
                eprintln!("[ai9] {}: refused: a follower killed by its landing (func_00547AA0's credit, Mission::kill): not written", x.name);
                x.refused = Some("a follower killed by its landing: not written".into());
            }
            self.collide.counts = counts;
            if let Some(e) = x.play.refused {
                eprintln!("[ai9] {}: its body refused: {e}", x.name);
                x.refused = Some(e.to_string());
            }
        }
        // the meetings' alerts (func_00558440 with 0x64FCC8, avoid 0) on the followers' alert records, in the order
        // the collides raised them (the player's, then the followers' by their census place): read by the next AI frame.
        // (lane ai8) The AI map's repels' func_00558030(&m_stamp, ai, &cell, false, dT) are PrePostTick's, after its own
        // CollidePlayers' raises (lane n50: each between the raises made up to its SEAL's step and the later ones; the
        // control, all after every raise): a push the gate let through on a stamp at bit 0 here is refused
        enum Ev {
            Meet(u32, u32),
            Repel(usize),
        }
        let mut evs: Vec<Ev> = Vec::with_capacity(raises.len() + repel_marks.len());
        let mut ri = 0;
        if gate_in_order {
            for &(n, upto) in &repel_marks {
                evs.extend(raises[ri..upto].iter().map(|&(t, m)| Ev::Meet(t, m)));
                ri = upto;
                evs.push(Ev::Repel(n));
            }
            evs.extend(raises[ri..].iter().map(|&(t, m)| Ev::Meet(t, m)));
        } else {
            evs.extend(raises.iter().map(|&(t, m)| Ev::Meet(t, m)));
            evs.extend(repel_marks.iter().map(|&(n, _)| Ev::Repel(n)));
        }
        if let Some(m) = self.mz.as_mut()
            && let Some(f) = m.free.as_mut()
        {
            let maps = m.aimaps.as_ref();
            let ak = f.follow.ai9.as_ref().map(|a| a.alert.clone());
            let clock = f.follow.clock;
            for ev in evs {
                match ev {
                    Ev::Meet(told, met) => {
                        let (Some(maps), Some(ak), Some(k)) = (maps, ak.as_ref(), k) else { continue };
                        let j = told as usize - 1;
                        let Some(fo) = f.follow.followers.get_mut(&j) else {
                            self.collide.counts.enemy_told += 1;
                            if self.collide.refused_said.insert("enemy") {
                                eprintln!("[ai13] CollidePlayers told an enemy AI of a meeting: its alert record is not carried (its AI not run record-free)");
                            }
                            continue;
                        };
                        let Some(at) = seen.iter().find(|s| s.id == met) else { continue };
                        let Some(loc) = maps.location(at.pos) else {
                            eprintln!("[ai13] func_00558440: the met SEAL's m_mapLocValid off the AI maps (not computed): the raise dropped");
                            continue;
                        };
                        // the follow's AI mode is 6 (SetAiMode inside the follow)
                        match fo.alert.seal(Some(6), told, met, loc.word(), k.amount, false, None, clock, ak) {
                            Ok(_) => self.collide.counts.alerts += 1,
                            Err(e) => eprintln!("[ai13] func_00558440 refused: {e}"),
                        }
                    }
                    Ev::Repel(n) => {
                        let x = &mut fl[n];
                        let Some(cell) = x.play.repelled.take() else { continue };
                        let mode = f.ctls.get(x.idx).and_then(|c| c.as_ref()).map(|c| c.mode);
                        let (Some(fo), Some(ak)) = (f.follow.followers.get_mut(&x.idx), ak.as_ref()) else {
                            x.refused.get_or_insert("the AI map's repel's raise (func_00558030): the alert record not carried".into());
                            continue;
                        };
                        if fo.alert.level & 1 != 0 {
                            x.refused.get_or_insert("the AI map's repel: CollidePlayers' raise set the stamp's bit 0 before the push (the push read it before)".into());
                            continue;
                        }
                        let dt = x.play.tick_dt.unwrap_or(1.0 / 60.0);
                        fo.alert.cell(mode, cell.word(), false, dt, clock, ak);
                        self.ab.repels += 1;
                    }
                }
            }
        }
        // (lane n50) each follower's CSealCtrlAi::PostTick stance step, after every body's PreTick and Tick: m_state as its
        // UpdateStance left it (a refused crouch included). A follower whose body did not tick here takes it at its next
        // frame's head (`sim::followai::frame`)
        if let Some(m) = self.mz.as_mut()
            && let (Some(maps), Some(f)) = (m.aimaps.as_ref(), m.free.as_mut())
        {
            for x in fl.iter_mut().filter(|x| x.refused.is_none()) {
                let Some(fo) = f.follow.followers.get_mut(&x.idx) else { continue };
                if let Err(e) = sim::followai::post_tick_stance(fo, maps, x.play.player.body.stack.state as i32) {
                    eprintln!("[ai9] {}: its PostTick's stance refused: {e}", x.name);
                    x.refused = Some(e);
                }
            }
        }
        // (lane aistate3) every 100 frames: each awake AI controller -- its stack, alertness band, speed and weapon kind, or
        // what refused it
        if let Some(x) = fl.first()
            && x.play.player.frames % 100 == 0
            && let Some(f) = self.mz.as_ref().and_then(|m| m.free.as_ref())
        {
            eprintln!("[as] frame {}: the awake AI controllers (func_0057D710 on the bodies {}, its draws {}; ai::STANCE on the bodies {}; teleports {}; SETANIMSET binds {}):", x.play.player.frames, self.ab.weapon_taken, self.ab.weapon_draws, self.ab.stances, self.ab.teleports, self.ab.binds);
            for (j, k) in f.ctls.iter().enumerate() {
                let Some(k) = k.as_ref().filter(|k| !k.asleep) else { continue };
                let name = f.seals.get(j).map_or(String::new(), |s| String::from_utf8_lossy(&s.name).into_owned());
                match &k.refused {
                    Some(r) => eprintln!("[as]   {name} (census {j}): refused: {r}"),
                    None => eprintln!(
                        "[as]   {name} (census {j}): stack {:?} band {} speed {} weapon {}",
                        k.stack.as_ref().map(|s| s.kinds.clone()),
                        k.aware.band(),
                        k.speed,
                        k.weapon
                    ),
                }
            }
        }
        if let Some(x) = fl.first()
            && x.play.player.frames % 300 == 0
        {
            eprintln!("[ai13] frame {}: CollidePlayers {:?}", x.play.player.frames, self.collide.counts);
            let (a, l) = (&self.ab, &self.lod);
            eprintln!(
                "[ab] frame {}: AI bodies ticked {} (driven {}, idle {} -- of them controller refused {}), asleep {}; refused now {}; UpdateLODFlags {} calls, {} of {} targets drawn, control (none drawn) differs on {}{}",
                x.play.player.frames, a.ticked, a.driven, a.idle, a.ctl_refused, a.asleep,
                fl.iter().filter(|x| x.refused.is_some()).count(), l.calls, l.drawn, l.walked, l.ctl_differ,
                l.refused.as_ref().map_or(String::new(), |r| format!("; refused: {r}"))
            );
            eprintln!("[ab25] frame {}: the idle frames by body (count, last): {:?}", x.play.player.frames, a.idle_by);
            if let Some(l) = self.tlive.as_ref() {
                eprintln!("[sn4] frame {}: target lists {} updates (removed {}, added {}, robin {}), inc {}{}", x.play.player.frames, l.frames, l.branches[0], l.branches[1], l.branches[2], l.lists.inc.len(), l.refused.as_ref().map_or(String::new(), |r| format!("; stopped: {r}")));
                eprintln!("[ab] frame {}: sight cone tests {} (an enemy in range), AIs whose sightings are computed {} of {} awake, lost {}", x.play.player.frames, l.cone_tests, f_awake(self).saturating_sub(l.sight_lost.len()), f_awake(self), l.sight_lost.len());
                eprintln!(
                    "[ab] frame {}: rays asked {}, registered {}, answered {}, seen {}, unperceived fades {}; first sightings {:?}; SetTarget {:?}; reactions not applied {:?}; aware {:?}",
                    x.play.player.frames, l.rays[0], l.rays[1], l.rays[2], l.rays[3], l.rays[4], l.sightings, l.set_targets, l.unapplied,
                    self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| f.ctls.iter().enumerate().filter_map(|(j, k)| k.as_ref().filter(|k| !k.asleep).map(|k| (j, k.aware.band(), k.aware.decay.value))).collect::<Vec<_>>())
                );
                eprintln!("[ab16] frame {}: the Navy's SetTarget by ShareTarget/SensorTick {:?} (ChooseWeapon took {} -- of them changed {} -- none {})", x.play.player.frames, l.navy_set, l.choose_counts[0], l.choose_counts[2], l.choose_counts[1]);
                // (lane aibody7) the player's own sightings
                let ps = &l.player;
                eprintln!(
                    "[ab7] frame {}: the player's sightings: cone tests {}, rays asked {}, answered {}, seen {}, Notify(0) {}; m_targetSum {:?}; first sightings {:?}; visibility {:?}{}",
                    x.play.player.frames, ps.counts[0], ps.counts[1], ps.counts[2], ps.counts[3], ps.counts[4], ps.sum, ps.sightings,
                    ps.snap.as_ref().map(|s| s.1.iter().filter(|x| x.1 != 0.0).collect::<Vec<_>>()),
                    ps.lost.as_ref().map_or(String::new(), |r| format!("; STOPPED: {r}"))
                );
                if let Some(f) = self.mz.as_ref().and_then(|m| m.free.as_ref()) {
                    eprintln!("[ab7] frame {}: snooze passes {} (computed {}), SetSnoozing {:?}", x.play.player.frames, f.snooze_passes[0], f.snooze_passes[1], f.snooze_calls);
                }
                for (k, v) in &l.sight_lost {
                    eprintln!("[ab]   census {k} lost: {v}");
                }
                // (lane aibody5) hearing judged: HandleEvent calls, taken by kind, SetAiAware / own events applied, reactions,
                // the AIs whose hearing is refused
                let h = &self.hear;
                eprintln!(
                    "[ab5] frame {}: hearing frames {}, walks {}, HandleEvent {}, taken {:?}, SetAiAware {}, own events {} (their looks {}), player footstep exact {} bounded {}, OnWeaponEvent segments met {} (HELPMEs {}), reacted (frame, census, kind) {:?}; refused {}; aware (all AIs) {:?}",
                    x.play.player.frames, h.frames, h.walks, h.calls, h.taken, h.awares, h.owns, h.event_looks, h.foot_exact, h.foot_bound, h.passes, h.helpmes,
                    &h.reacted[h.reacted.len().saturating_sub(12)..], h.lost.len(),
                    self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| f.ctls.iter().enumerate().filter_map(|(j, k)| k.as_ref().map(|k| (j, k.asleep, k.aware.band(), k.aware.timer, k.aware.decay.value))).collect::<Vec<_>>())
                );
                for (k, v) in &h.lost {
                    eprintln!("[ab5]   census {k} hearing refused: {v}");
                }
                // (lane aibody11) func_00572240's takes (census, shooter, distance) and each AI's m_underfire / m_courage
                if !h.alerts.is_empty() {
                    eprintln!(
                        "[ab11] frame {}: under fire {} (last {:?}); m_underfire {:?}",
                        x.play.player.frames,
                        h.alerts.len(),
                        &h.alerts[h.alerts.len().saturating_sub(6)..],
                        self.mz.as_ref().and_then(|m| m.free.as_ref()).map(|f| f
                            .ctls
                            .iter()
                            .enumerate()
                            .filter_map(|(j, k)| k.as_ref().filter(|k| k.underfire.value != 0.0).map(|k| (j, k.underfire.value, k.courage.map(|c| c.value))))
                            .collect::<Vec<_>>())
                    );
                }
                if let Some(f) = self.mz.as_ref().and_then(|m| m.free.as_ref()) {
                    for (j, k) in f.ctls.iter().enumerate() {
                        if let Some(r) = k.as_ref().filter(|k| !k.asleep).and_then(|k| k.refused.as_ref()) {
                            eprintln!("[ab5]   census {j} controller refused (no EventTick here): {r}");
                        }
                    }
                }
                eprintln!(
                    "[ai18] frame {}: AttackTick no body yet {}, sprays {}, let go {}, out {}, gate reached {} (TARGET pushed {}; func_005658D0 let go {}; cone tested {}, failed {}, tail run {}; tail done {}, ready {}, fired {}; callouts {} / {}, func_00565D30 {}); stopped {:?}; not applied {:?}",
                    x.play.player.frames, l.attack_nobody, l.attack_counts[0], l.attack_counts[1], l.attack_counts[2], l.attack_counts[3], l.attack_counts_gate_push, l.attack_counts_gate[0], l.attack_counts_gate[1], l.attack_counts_gate[2], l.attack_counts_gate[3], l.attack_counts_tail[0], l.attack_counts_tail[1], l.attack_counts_tail[2], l.attack_counts_callout[0], l.attack_counts_callout[1], l.attack_counts_callout[2], l.attack_refused, l.attack_unapplied
                );
            }
        }
        for x in fl.iter().filter(|x| x.refused.is_none()) {
            if let Some(ch) = self.chars.as_mut()
                && let Some(s) = ch.seals.iter_mut().find(|s| s.0.child == x.play.child)
            {
                x.play.pose(&mut s.0.seal);
                if let Some(w) = self.world.as_mut() {
                    w.tree.children[x.play.child] = s.0.seal.node.clone();
                }
                for (k, m) in s.0.seal.palette().into_iter().enumerate() {
                    self.pipe.chars.palettes.insert((x.play.child, k as u32), m);
                }
            }
        }
        self.followers = fl;
    }

    /// The follower's frame after its tick's step (whole, or its Tick half): what it refused, the AB20 trace, a walk's
    /// bound set, a push the frame did not reach, the tick parked at CollidePlayers.
    /// (lane ai5) Body `j`'s PreTick half at its AI's turn in the walk's ai_tick: entity_pre_tick runs each SEAL's
    /// CZSealBody::PreTick whole -- its controller's PreTick (the sensing and StateTick just run), then the body's stance
    /// and pushes (PickVariant's draws) -- before the next AI's. The effects its StateTick left (`drain_fx`; the band's
    /// takes kept for its Tick), its PreTick's inputs, then the half, its picks on the stream `r` here. Its Tick half
    /// waits for `followers_tick` (after the walk, whose effects apply between the two).
    pub(crate) fn body_turn(&mut self, j: usize, f: &mut client::mzfree::Free, maps: Option<&sim::aimap::AiMaps>, r: &mut client::particles::Rand) {
        let Some(n) = self.followers.iter().position(|x| x.idx == j && x.refused.is_none()) else { return };
        let Some((held, sleep, suspended)) = self.pre_sleep.clone() else { return };
        let hk = sim::hold::Consts::new(&self.ovl.zsealetc);
        let mut fl = std::mem::take(&mut self.followers);
        let x = &mut fl[n];
        x.pre_turn = true;
        let bf = drain_fx(f, j, true).map(|(bf, _)| bf).unwrap_or_default();
        let clock = f.follow.clock;
        let (held_now, sleep_now) = (held.get(j).copied().unwrap_or(false), sleep.get(j).copied().flatten());
        let thr_held = Self::body_fx(&mut body_cx!(self), x, bf, true, hk.as_ref(), clock, held_now, sleep_now, f, &mut || r.next());
        if x.refused.is_none() {
            let ctl_refused = f.ctls.get(j).and_then(|c| c.as_ref()).and_then(|c| c.refused.clone());
            let pi = PreIn {
                sleep: sleep_now,
                lod: Some(self.lod_of(j)),
                steps: self.lod_steps(j),
                out: f.follow.outs.get(&j),
                stopped: None,
                dozing: suspended.get(j).copied().unwrap_or(false),
                fol: None,
                refused: ctl_refused.as_ref(),
            };
            match repel_in(maps, f, j, x.play.player.pos, x.play.player.body.alive, sim::ai::Brain::repel(&self.ovl.zsealetc)) {
                Ok(r) => x.play.ai_repel = r,
                Err(e) => {
                    eprintln!("[ab] {}: its body refused: {e}", x.name);
                    x.refused = Some(e);
                }
            }
            if x.refused.is_none()
                && Self::body_pre_in(&mut body_cx!(self), x, thr_held, pi)
                && let Some(w) = self.world.as_ref()
            {
                let pad = crate::play::Pad { down: [false; 16], raw: [0x80; 4], pressure: 0.0 };
                x.play.player.rand = sim::ai::Lcg(r.state);
                x.play.split_pre = true;
                x.play.step_with(&pad, 1.0 / 60.0, w, &self.engine.assets, None, &mut |_, _, _| Ok(true));
                x.play.split_pre = false;
                // the stream past its picks
                let mut g = sim::ai::Lcg(r.state);
                let mut k = 0u64;
                while g.0 != x.play.player.rand.0 && k < 4096 {
                    g.rand();
                    k += 1;
                }
                r.state = x.play.player.rand.0;
                r.draws += k;
            }
        }
        self.followers = fl;
    }

    /// (lane ai5) The effects a controller left for body `x` (`bf`) applied on it, in the order they were (lanes aibody6
    /// .. aibody25): the reloads, the hold (`hold`: func_0056C550 at its PreTick's end, once a frame), the order anims
    /// (their draws `rnd`), a teleport, the weapon takes, the spray, the stances, the walk's anims. Whether the hold
    /// zeroed its throttles; `x.refused` set where the body refuses.
    #[allow(clippy::too_many_arguments)]
    fn body_fx(
        bc: &mut BodyCx,
        x: &mut Follower,
        mut bf: BodyFx,
        hold: bool,
        hk: Option<&sim::hold::Consts>,
        clock: f32,
        held_now: bool,
        sleep_now: Option<bool>,
        f: &mut client::mzfree::Free,
        rnd: &mut dyn FnMut() -> i32,
    ) -> bool {
        // (lane aibody12) the reload's body side, in the order the state asked it
        for fx in std::mem::take(&mut bf.reload) {
            let cx = x.play.setup.ctx();
            let r = match fx {
                Some(ws) => x.play.player.ai_set_weapon_state(ws).map(|_| ()),
                None => x.play.player.ai_reload(&cx).map(|b| {
                    if b {
                        bc.ab.reloads += 1;
                    } else {
                        bc.ab.reloads_not += 1;
                    }
                }),
            };
            if let Err(e) = r {
                x.refused.get_or_insert(format!("CAiSReload's body side: {e}"));
            }
        }
        // (lane aibody15) func_0056C550's hold (PreTick's end, before this frame's Tick asked anything): func_005712F0(ai,
        // m_sound) -- the word's anim on top of the body's blends, not past its time (nor, priority bit 8, the band
        // past its level): all four throttles 0, the ramp not run (the controller's ramp words zeroed too); not held,
        // the word forgotten
        let mut thr_held = false;
        if let (true, Some(hk)) = (hold, hk)
            && let Some(Some(c)) = f.ctls.get_mut(x.idx)
            && c.sound.anim != -1
        {
            let top = x.play.player.body.stack.top().map_or(-1, |b| b.anim_type as i32);
            let (anim, aware) = (c.sound.anim, c.aware.decay.value);
            if sim::hold::holds(hk, &mut c.sound, anim, top, clock, aware, false) {
                thr_held = true;
                bc.ab.order_held += 1;
                if let Some(fo) = f.follow.followers.get_mut(&x.idx) {
                    fo.thr = [0.0; 4];
                }
            } else {
                c.sound.anim = -1;
            }
        }
        // (lane aibody15) the order anims this frame's Tick asked (CAiSShotAt::OnSignal(0)'s func_00571010(ai,
        // func_00609530(0), 2, 11)): func_00609530's pick (its draw the controller's, in place), then func_00571150 --
        // the word forgotten, `Body::ai_anim` (ClearToBase and the push; its pops' weighted picks drawn here, at the
        // body's turn, as the flinch's), made: the word set (data_0064FE50 past the clock, the band in the priority)
        for (draw, kind, pri, band, state) in std::mem::take(&mut bf.orders) {
            let r = (|| -> Result<bool, String> {
                let hk = hk.ok_or("data_0064FE50 / the alert bands (OVL2) not read")?;
                let mut d = draw;
                let anim = sim::hold::pick_order(&x.play.setup.types, kind as usize, &mut || d.take().unwrap_or(0))?;
                let mut word = f.ctls.get(x.idx).and_then(|c| c.as_ref()).map(|c| c.sound).ok_or("the controller")?;
                let b = &mut x.play.player.body;
                let cx = x.play.setup.ctx();
                let made = sim::hold::order(hk, &mut word, anim, pri, band, clock, || {
                    *cx.draws.borrow_mut() = Some(sim::machine::Draws::from_stream(sim::ai::Lcg(0)));
                    let dry = b.clone().ai_anim(&cx, anim, state);
                    let n = cx.draws.borrow().as_ref().map_or(0, |d| d.taken);
                    let r = dry.and_then(|_| {
                        let v: Vec<i32> = (0..n).map(|_| rnd()).collect();
                        *cx.draws.borrow_mut() = Some(sim::machine::Draws::values(b.weapon_id, &v));
                        b.ai_anim(&cx, anim, state)
                    });
                    *cx.draws.borrow_mut() = None;
                    r.map_err(|e| e.to_string())
                })?;
                if let Some(Some(c)) = f.ctls.get_mut(x.idx).map(|c| c.as_mut()) {
                    c.sound = word;
                }
                eprintln!("[ab] {}: the order anim {anim} (band {band}): made {made:?}", x.name);
                Ok(made == Some(true))
            })();
            match r {
                Ok(true) => bc.ab.orders_made += 1,
                Ok(false) => {}
                Err(e) => {
                    let e = format!("func_00571150 (the order anim): {e}");
                    eprintln!("[ab] {}: its body refused: {e}", x.name);
                    x.refused = Some(e);
                }
            }
        }
        if x.refused.is_some() {
            return thr_held;
        }
        if let Some(m) = bf.teleport.take() {
            // (lane aibody10) CZSealBody::TeleportTo(const CMatrix *) (seal.cpp 0x546CF0) on the body's words, held
            // to the records' pops (suspend_record: 160/160 next S lines)
            x.play.player.teleport_to(&m);
            bc.ab.teleports += 1;
            eprintln!("[ab10] {}: woken (the suspended state's pop): TeleportTo {:?}", x.name, &m[12..15]);
        }
        if let Some(ws) = Some(std::mem::take(&mut bf.takes)).filter(|w| !w.is_empty()) {
            // (lane aibody6) a weighted GetScript's PickVariant rand()s were drawn from the game's stream at the call
            // (the controller's `draw_takes`, its plan this body's lookups): the picks made here from those draws, every
            // one taken; a take not drawn (no plan) refuses a weighted pick
            let cx = x.play.setup.ctx();
            let r = ws.iter().try_for_each(|(w, d)| {
                *cx.draws.borrow_mut() = d.as_ref().map(|v| sim::machine::Draws::any(v));
                sim::aipose::take_weapon_kind(&mut x.play.player.body, &cx, *w)?;
                match cx.draws.borrow().as_ref() {
                    Some(d) if !d.queue.is_empty() => Err("a GetScript draw the plan took that the body's lookups did not"),
                    _ => Ok(()),
                }
            });
            let nd: usize = ws.iter().map(|w| w.1.as_ref().map_or(0, |v| v.len())).sum();
            let ws: Vec<i32> = ws.iter().map(|w| w.0).collect();
            if r.is_ok() {
                bc.ab.weapon_draws += nd;
            }
            match r {
                Ok(()) => bc.ab.weapon_taken += ws.len(),
                Err(e) => {
                    let e = format!("func_0057D710 (ai::SETANIMSET's weapon kind {ws:?}): {e}");
                    eprintln!("[ab] {}: its body refused: {e}", x.name);
                    x.refused = Some(e);
                    return thr_held;
                }
            }
        }
        // (lane ai24) the pursuit's SetSprayTimer on this body and its attack words
        if let Some(t) = bf.spray.take() {
            let r = match bc.tlive.as_deref_mut() {
                Some(l) => crate::tlist::spray_timer(l, x.idx, &mut x.play, t),
                None => Err("SetSprayTimer: the target lists not live".into()),
            };
            if let Err(e) = r {
                eprintln!("[ab] {}: its body refused: {e}", x.name);
                x.refused = Some(e);
                return thr_held;
            }
        }
        for (st, peek) in std::mem::take(&mut bf.stances) {
            let b = &mut x.play.player.body;
            if let Some(st) = st {
                b.desired_state = st;
            }
            if let Some(peek) = peek {
                b.desired_stance = peek;
            }
            bc.ab.stances += 1;
        }
        // (lane aibody19) the walk's ANIMATE on this body: pushed in its frame after PreTick (`walk_anims_run`)
        let mut wa = std::mem::take(&mut bf.walk_anims);
        let wt = bf.top;
        // (lane aibody25) the script's own binds on a held body (the film's SetAiEnabled pushes and pops the suspended
        // state while PreTick returns early): BindAnimSet of the set already bound does nothing (bind_anim_set's first
        // test) -- taken here; another set on a held body is refused below as before
        if sleep_now == Some(true) {
            let cur = x.play.setup.set;
            let set530 = x.play.player.body.set_530;
            wa.retain(|w| match w {
                Err((n, aside)) if n.is_empty() => {
                    let to = if *aside {
                        x.script_m78 = Some(cur);
                        set530
                    } else {
                        x.script_m78.take()
                    };
                    to != Some(cur) && to.is_some() || (*aside && to.is_none())
                }
                _ => true,
            });
        }
        if !wa.is_empty() || wt.is_some() {
            // (lane aibody25) a body held by the suspended state's PreTick arm (the film's freeze): func_00571150 pushes
            // at the walk's call, not in the body's Tick (which returns at m_doPostTick) -- pushed now, not ticked
            
            if sleep_now == Some(true) && !held_now {
                let e = "ai::ANIMATE on a sleeping body (its frame keeps dT only: the push not run)".to_string();
                eprintln!("[ab] {}: its body refused: {e}", x.name);
                x.refused = Some(e);
                return thr_held;
            }
            let mut ops = Vec::with_capacity(wa.len());
            for w in &wa {
                match w {
                    Ok((a, st)) => {
                        eprintln!("[ab] {} frame {}: ai::ANIMATE asks anim {a} (top {:?})", x.name, x.play.player.frames, x.play.player.body.stack.top().map(|t| t.anim_type));
                        ops.push(sim::machine::WalkOp::Anim(*a, *st));
                    }
                    // (lane aibody25) the script's own binds: m_78 = m_animset, BindAnimSet(m_530); later BindAnimSet(m_78)
                    Err((n, aside)) if n.is_empty() => {
                        let b = &x.play.player.body;
                        let to = if *aside {
                            x.script_m78 = Some(x.play.setup.set);
                            b.set_530
                        } else if b.alive {
                            x.script_m78.take()
                        } else {
                            x.script_m78 = None;
                            None
                        };
                        match to {
                            Some(set) => {
                                eprintln!("[ab25] {} frame {}: CAiSScript::OnSignal({}) binds set {set}", x.name, x.play.player.frames, if *aside { 2 } else { 3 });
                                ops.push(sim::machine::WalkOp::Bind(set, false));
                            }
                            None if *aside => {
                                x.refused.get_or_insert("CAiSScript::OnSignal(2): BindAnimSet(m_530) -- the body's m_530 not known".into());
                            }
                            None => {}
                        }
                    }
                    Err((n, keep)) => match x.play.setup.sets.find(n) {
                        Some(set) => {
                            eprintln!("[ab20] {} frame {}: ai::SETANIMSET binds {:?} (set {set}, from {}; top {:?})", x.name, x.play.player.frames, String::from_utf8_lossy(n), x.play.setup.set, x.play.player.body.stack.top().map(|t| t.anim_type));
                            bc.ab.binds += 1;
                            ops.push(sim::machine::WalkOp::Bind(set, *keep));
                        }
                        // AnimSet::Find's null: func_0058C4B0 answers 0 and binds nothing
                        None => eprintln!("[ab20] {}: ai::SETANIMSET's set {:?} not found (nothing bound)", x.name, String::from_utf8_lossy(n)),
                    },
                }
            }
            x.play.player.body.walk_anims = ops;
            x.play.player.body.walk_top = wt;
            if held_now && sleep_now == Some(true) {
                let cx = x.play.setup.ctx();
                if let Err(e) = sim::play::Player::walk_anims_run(&mut x.play.player.body, &cx) {
                    let e = format!("ai::ANIMATE on a held body: {e}");
                    eprintln!("[ab] {}: its body refused: {e}", x.name);
                    x.refused = Some(e);
                    return thr_held;
                }
                eprintln!("[ab25] {} frame {}: the walk's ops pushed on a held body", x.name, x.play.player.frames);
            }
        }
        thr_held
    }

    /// (lane ai5) Body `x`'s PreTick inputs (`pi`): asleep (dT only: false), its LOD flags and blink, its controller's
    /// throttles and stance. Whether its PreTick runs.
    fn body_pre_in(bc: &mut BodyCx, x: &mut Follower, thr_held: bool, pi: PreIn) -> bool {
        // (lane aibody) the AI's PreTick answer: asleep or dozing, the body only keeps dT
        if pi.sleep == Some(true) {
            x.play.player.asleep_tick(bc.asleep_dt);
            bc.ab.asleep += 1;
            return false;
        }
        // (lane aibody) UpdateLODFlags' flags on this SEAL (the player's PreTick, this frame)
        match pi.lod {
            Some(Ok(l)) => {
                x.play.ai_lod = Some((l.interpolate, l.lean, l.recoil));
                // (lane ai4) m_blink_eyes and CBlink (its first wait the making's)
                if x.play.player.blink.is_none()
                    && let Some(&t) = bc.blink_made.get(&x.name)
                {
                    x.play.player.blink = Some(sim::pose::Blink::new(t));
                }
                if let Some(b) = x.play.player.blink.as_mut() {
                    b.eyes = l.blink;
                }
                x.play.player.ai_steps = pi.steps;
            }
            Some(Err(e)) => {
                eprintln!("[ab] {}: its body refused: {e}", x.name);
                x.refused = Some(e.clone());
                return false;
            }
            None => {}
        }
        if x.enemy {
            // lane aigoto: an enemy ai::GOTO moved -- its controller's mode-3 (or mode-1) frame's throttles and stance
            // (lane aiframe1) or the out the walk's StopThrottles dropped: the body's PreTick took its throttles first
            let goto = pi.out.map(|o| (o.thr, o.stance, o.fudge_m, o.fudge_w)).or_else(|| pi.stopped.map(|o| (o.thr, None, o.fudge_m, o.fudge_w)));
            x.play.ai_stopped = pi.out.is_none() && pi.stopped.is_some();
            // (lane aibody9) a dozing SEAL under the suspended state: no Tick (PreTick's early return), so its
            // throttles stay where CAiSSuspended::OnSignal(0)'s StopThrottles(false) left them -- zero -- its stance
            // unasked and its fudge velocities the last Tick's
            let dozing = pi.dozing;
            let held = x.play.ai_drive.map_or(([0.0; 3], [0.0; 3]), |d| (d.2, d.3));
            let goto = if dozing { Some(([0.0; 4], None, held.0, held.1)) } else { goto };
            let d = match bc.enemy_drive.remove(&x.idx).or(goto) {
                Some(d) => {
                    bc.ab.driven += 1;
                    if goto.is_some() && x.play.player.frames % 100 == 0 {
                        eprintln!(
                            "[ag] {} frame {}: pos {:?} thr {:?} stance {:?}{}",
                            x.name,
                            x.play.player.frames,
                            x.play.player.pos,
                            d.0,
                            d.1,
                            pi.fol.unwrap_or("")
                        );
                    }
                    // (lane aibody23) AB_TRACE=NAME[:FROM-TO]: a named body's every frame (the place, the velocity, the
                    // ground, the throttles) -- a harness trace
                    if let Ok(t) = std::env::var("AB_TRACE") {
                        let mut it = t.splitn(2, ':');
                        let nm = it.next().unwrap_or("");
                        let (lo, hi) = it.next().and_then(|r| r.split_once('-')).map_or((0, usize::MAX), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(usize::MAX)));
                        let fr = x.play.player.frames;
                        if x.name == nm && fr >= lo && fr <= hi {
                            let p = &x.play.player;
                            eprintln!("[abt] {} {}: pos {:?} vel {:?} alt {:?} n {:?} fl {:x} thr {:?} st {:?}", x.name, fr, p.pos, p.vel_w, p.alt.pos, p.alt.norm, p.alt.flags, d.0, d.1);
                        }
                    }
                    d
                }
                None => {
                    // STAND-IN, said: CSealCtrlAi::Tick's throttles not given (lane ai15's) -- zero, an idle enemy
                    bc.ab.idle += 1;
                    let e = bc.ab.idle_by.entry(x.name.clone()).or_default();
                    e.0 += 1;
                    e.1 = x.play.player.frames;
                    if let Some(e) = pi.refused {
                        bc.ab.ctl_refused += 1;
                        if bc.ab.said.insert(x.idx) {
                            eprintln!("[ab] {}: its controller refused ({e}): its body on zero throttles (STAND-IN)", x.name);
                        }
                    } else if bc.ab.said.insert(x.idx) {
                        eprintln!("[ab] {}: awake, its controller's throttles not given (CSealCtrlAi::Tick, lane ai15): zero (an idle enemy)", x.name);
                    }
                    ([0.0; 4], None, [0.0; 3], [0.0; 3])
                }
            };
            // (lane aibody15) the hold: the throttles 0 (the stance asked and the fudges are PostTick's and Tick's)
            let d = if thr_held { ([0.0; 4], d.1, d.2, d.3) } else { d };
            x.play.ai_drive = Some(d);
            bc.ab.ticked += 1;
        } else {
            // (lane aiframe1) a follower its walk stopped this frame (the film's SetAiEnabled(false) after PreTick said
            // tick): the body's Tick runs on the throttles its PreTick took (cb-shoot-3: the teammates' idle advanced at
            // frame 1, their down probe asked)
            let (o, was_stopped) = match (pi.out, pi.stopped) {
                (Some(o), _) => (o, false),
                (None, Some(o)) => (o, true),
                (None, None) => {
                    if let Some(e) = pi.refused {
                        eprintln!("[ai9] {}: its controller refused: {e} (the body held)", x.name);
                        x.refused = Some(e.clone());
                    }
                    return false;
                }
            };
            x.play.ai_drive = Some((if thr_held { [0.0; 4] } else { o.thr }, if was_stopped { None } else { o.stance }, o.fudge_m, o.fudge_w));
            x.play.ai_stopped = was_stopped;
            if x.play.player.frames % 60 == 0 {
                eprintln!("[ai9] {} frame {}: pos {:?} step {} thr {:?} stance {:?} state {}", x.name, x.play.player.frames, x.play.player.pos, o.step, o.thr, o.stance, x.play.player.body.stack.state);
            }
        }
        // (lane pplayer11) the SEAL's health in for a landing's HandleFallingDamage (out after its tick's end)
        x.play.player.body.fall_health = bc.combat.and_then(|c| c.victim_health(x.idx));
        // (lane n50) HandleBloodDrip on its PrePostTick (its health known: the combat's)
        if x.play.player.blood.is_none() && x.play.player.body.fall_health.is_some() {
            x.play.player.blood = bc.blood_textures.map(|textures| sim::play::BloodDrip { textures, ..Default::default() });
        }
        x.play.tick_dt = bc.tick_dt;
        true
    }

    fn after_step(ab: &mut AbCounts, x: &mut Follower, parked: &mut Vec<usize>, n: usize) {
        if let (Some(e), None) = (x.play.refused.as_ref(), x.refused.as_ref())
            && ab.frame_said.insert(x.idx)
        {
            eprintln!("[ab19] {} frame {}: its frame refused: {e} (item {}, top {:?})", x.name, x.play.player.frames, x.play.player.body.item, x.play.player.body.stack.top().map(|t| t.anim_type));
        }
        // (lane aibody20) AB20_TRACE=NAME: the body's machine after each frame (item, set, the stack's types and states)
        if std::env::var("AB20_TRACE").is_ok_and(|n| n == x.name) {
            let b = &x.play.player.body;
            let st: Vec<(i16, i8)> = b.stack.blends.iter().map(|t| (t.anim_type, t.state)).collect();
            eprintln!("[ab20] {} frame {}: item {} set {} state {} desired {} stack {st:?} refused {:?}", x.name, x.play.player.frames, b.item, x.play.setup.set, b.stack.state, b.desired_state, x.refused);
            if x.play.player.frames == 1 {
                let n: Vec<String> = [1, 16, 83, 98, 347].iter().map(|&t| format!("{t}={}", String::from_utf8_lossy(x.play.setup.sets.type_name(t).unwrap_or(b"?")))).collect();
                eprintln!("[ab20] {} types: {}", x.name, n.join(" "));
            }
        }
        // (lane aibody20) a walk's BindAnimSet: the set the frame's Ctx bound is the body's from here on
        if let Some(set) = x.play.player.body.bound_set.take() {
            x.play.setup.set = set;
        }
        if !x.play.player.body.walk_anims.is_empty() && x.refused.is_none() {
            x.refused = Some("ai::ANIMATE: the body's frame did not reach its Tick (the walk's push not run)".into());
        }
        if x.play.parked.is_some() {
            parked.push(n);
        }
    }

    /// (lane ai28) Each awake enemy's PostTick's CSealCtrlAi::Tick head: the gate (m_aibit21 -- InitAiBrain's true, no
    /// writer clears it -- and the top state's CanScan: CAiSFlee and CAiSRescued no, CAiSAction by its m_84 -- not
    /// carried: refused --, any other and the empty stack's _unknown yes), then CSealCtrl::ScanTick on the controller's
    /// carried look (`sim::scan`, held to lane S19's lines) from the body as the last frame left it (lane ai2: run at its Tick's head): its quaternion, its head
    /// (GetHeadParams: the head part through the node's matrix), the body's SetLookDir on its own CLook
    /// (`LookState::seal_set_look_dir`: CanHeadLook, CLook::SetLookDir), SetGoalDir(1) on the controller's goal, the
    /// draws on the game's stream, the shared side data_00650DD0. ai_slice0 is not carried: a look whose flags are 0
    /// (ScanTick then runs only on the slice's turn) refuses.
    /// (lane ai4) CSealCtrlAi::Tick's band take (func_005604D0 -> func_0058C5D0 -> func_0057D710) on the body as its
    /// PreTick left it, after its ScanTick: each blend's representative looked up again for the weapon kind, the
    /// weighted lookups' PickVariant draws from the game's stream now (the record: `sC`, then 83c3e32, then the speed's
    /// `s` line). A failure refuses the body.
    /// (lane n50) a SHOTAT push's OnSignal(0) draws at the AI's Tick half (`Free::shotat_late`): the wait,
    /// `Random(0.05, 0.2)` (min, range), then CSealCtrl::PlayAiSound(13, 0.15)'s Chance -- played, PlayAt queues the
    /// voice at the body's m_posW.
    fn shotat_late(mz: &mut Option<client::mzanim::Mission>, x: &Follower) {
        let Some(m) = mz.as_mut() else { return };
        if !m.free.as_ref().is_some_and(|f| f.shotat_late.contains(&x.idx)) {
            return;
        }
        let a = m.draw();
        let b = m.draw();
        let Some(f) = m.free.as_mut() else { return };
        f.shotat_late.retain(|&i| i != x.idx);
        if let Some(k) = f.ctls.get_mut(x.idx).and_then(|k| k.as_mut()) {
            // (lane n50) the push's own-stack signals (SIGNAL_2 to the covered state, SIGNAL_0 to SHOTAT) each end in
            // ClearGoal(GOAL_NONE) HERE, after the AI's ScanTick: corpseC 1551's able2 -- `G 1 1` (ScanTick's
            // SetGoalDir(1)), then `Q 19`, then two `X 0 .. -> 0 0 0` (CAiState::Signal). Cleared only at mzfree's
            // push, ScanTick's goal stood into the next frame's throttles (a turn where the record stops: 21 for 17).
            // Control N50_SHOTAT_GOAL_EARLY=1 (the clear at the push alone)
            if std::env::var("N50_SHOTAT_GOAL_EARLY").map_or(true, |v| v != "1") {
                sim::goal::clear_goal(&mut k.goal, 0);
            }
            if let Some(s) = k.sshotat.as_mut() {
                s.time = 0.05 + 0.2 * sim::shotat::unit(a);
            }
        }
        if 0.0f32 + 1.0f32 * (4.656_613e-10f32 * b as f32) <= 0.15 {
            client::vocal::play_at(x.idx, 13, Some(x.play.player.pos));
        }
    }

    fn tick_take(mz: &mut Option<client::mzanim::Mission>, ab: &mut AbCounts, x: &mut Follower, ws: &[i32]) {
        let r = (|| -> Result<usize, String> {
            let m = mz.as_mut().ok_or("no mission")?;
            let sets = x.take_sets.get_or_insert_with(|| std::sync::Arc::new(x.play.setup.sets.clone())).clone();
            let mut n = 0;
            for &w in ws {
                let w = if w == KIND1_DRAW {
                    let r = m.draw();
                    let f = m.free.as_mut().ok_or("no free loop")?;
                    let c = f.ai_consts.ok_or("the AI's constants not read")?;
                    let k = f.ctls.get_mut(x.idx).and_then(|k| k.as_mut()).ok_or("its controller")?;
                    match k.kind1_drawn(&c, r)? {
                        Some(w) => w,
                        None => continue,
                    }
                } else {
                    w
                };
                let reps: Vec<i32> = x.play.player.body.stack.blends.iter().rev().filter_map(|b| b.anims.first().map(|a| a.id as i32)).collect();
                let plan = sim::aitask::TakePlan::of(sets.clone(), x.play.setup.set, reps);
                let d = (plan.0)(w, &mut || m.draw())?;
                n += d.len();
                let cx = x.play.setup.ctx();
                *cx.draws.borrow_mut() = Some(sim::machine::Draws::any(&d));
                sim::aipose::take_weapon_kind(&mut x.play.player.body, &cx, w).map_err(|e| e.to_string())?;
                if cx.draws.borrow().as_ref().is_some_and(|d| !d.queue.is_empty()) {
                    return Err("a GetScript draw the plan took that the body's lookups did not".into());
                }
            }
            Ok(n)
        })();
        match r {
            Ok(n) => {
                ab.weapon_draws += n;
                ab.weapon_taken += ws.len();
            }
            Err(e) => {
                let e = format!("func_0057D710 (CSealCtrlAi::Tick's band weapon kind {ws:?}): {e}");
                eprintln!("[ab] {}: its body refused: {e}", x.name);
                x.refused = Some(e);
            }
        }
    }

    fn scan_tick(mz: &mut Option<client::mzanim::Mission>, dt: f32, x: &mut Follower, pre_sleep: &[Option<bool>]) {
        let Some(m) = mz.as_mut() else { return };
        let Some(f) = m.free.as_mut() else { return };
        let Some(sk) = f.scan else { return };
        if x.refused.is_some() {
            return;
        }
        {
            let i = x.idx;
            let Some(Some(k)) = f.ctls.get_mut(i) else { return };
            let slept = pre_sleep.get(i).copied().flatten().unwrap_or(k.asleep || k.snoozing);
            if k.refused.is_some() || slept || k.look.is_none() || !x.play.player.body.alive {
                return;
            }
            let r = (|| -> Result<sim::scan::Out, String> {
                let top = k.stack.as_ref().ok_or("ScanTick's gate: the state stack not computed")?.kinds.first().copied();
                let can = match top {
                    Some(15) | Some(17) => false,
                    Some(sim::stack::ACTION) => return Err("ScanTick's gate: CAiSAction::CanScan (its m_84) not carried".into()),
                    _ => true,
                };
                if !can {
                    return Ok(sim::scan::Out::default());
                }
                let l = k.look.as_mut().unwrap();
                if l.flags == 0 {
                    return Err("ScanTick: ai_slice0 (the frame's slice) not carried and the look's flags 0".into());
                }
                let pl = &mut x.play.player;
                let src = crate::collide::BodySrc::of(x.play.child, pl, false);
                let vu0 = &mut x.play.vu0;
                let (head, _) = src.part_w(vu0, "head")?;
                let cx = x.play.setup.ctx();
                let chl = sim::mrun::can_head_look(&cx, &pl.body)?;
                let lim = x.play.setup.aim_lim;
                let inp = sim::scan::In { slice: false, quat: pl.quat, head, side: f.scan_side, reach: 0.0, dt, settled: true };
                let body_look = pl.ai_look.as_mut().ok_or("ScanTick: the body's look (CLook) not made")?;
                let mut n = 0usize;
                let rand = &mut m.ps.rand;
                let mut rd = || {
                    n += 1;
                    rand.next()
                };
                let mut d = sim::goal::LiveDraws { rand: &mut rd, used: 0 };
                let mut settle = |v: &mut sim::body::Vu0, dir: [f32; 3], rate: f32| body_look.seal_set_look_dir(v, &lim, chl, dir, rate);
                let o = sim::scan::scan_tick_with(l, &inp, &sk, vu0, &mut d, sim::scan::Neg::default(), &mut settle)?;
                f.look_counts.draws += n;
                Ok(o)
            })();
            if std::env::var_os("N69").is_some() && i == 2 {
                eprintln!("[n69s] scan {:?} quat {:?} pos {:?}", r.as_ref().map(|o| (o.ran, o.goal_dir, o.look_dir, o.cleared)), x.play.player.quat.0, x.play.player.pos);
            }
            match r {
                Ok(o) => {
                    let k = f.ctls[i].as_mut().unwrap();
                    if o.ran {
                        f.look_counts.scans += 1;
                        f.scan_side = o.side;
                        k.look_mode = k.look.map(|l| l.mode as u8);
                    }
                    if o.look_dir.is_some() {
                        f.look_counts.scan_look_dirs += 1;
                    }
                    if let Some(dir) = o.goal_dir {
                        // SetGoalDir((GOAL_TYPE)1, &dir, false): the facing the node matrix's -row 2
                        let q = x.play.player.quat;
                        let mm = sim::throw::node_matrix(&q.0, x.play.player.pos);
                        sim::goal::set_goal_dir(&mut k.goal, 1, Some(dir), false, [-mm[8], -mm[10]]);
                        f.look_counts.scan_goal_dirs += 1;
                    }
                    f.look_counts.scan_clears += o.cleared as usize;
                }
                Err(e) => {
                    eprintln!("[ai28] {}: ScanTick refused: {e}", x.name);
                    let k = f.ctls[i].as_mut().unwrap();
                    k.look = None;
                    k.look_mode = None;
                    k.refused.get_or_insert(format!("CSealCtrlAi::Tick's ScanTick: {e}"));
                }
            }
        }
    }

    /// (lane ai14) The down probes asked this frame with the bodies near in their batch: the records' batch meets
    /// every body as THIS frame's PrePostTick left it (`tests/probe_bodies_record.rs`: s36-refuseC 9,731 / 9,731
    /// probes, the last frame's bodies the control), but the viewer ticks the player whole before the followers and
    /// each follower whole in turn, so the probes took the bodies as the frame's start had them. Each is asked again
    /// here on the bodies at the frame's end (the player's and the followers' parts and places now); a difference is
    /// counted and said (`probe_stale`), as ai13's `player_stale`.
    pub(crate) fn probe_recheck(&mut self, p: &mut crate::play::Play) {
        let mut asks: Vec<(usize, Vec<(sim::collide::Set, Vec<([u32; 3], Vec<u8>)>)>)> = vec![(p.child, std::mem::take(&mut p.down_chars))];
        for x in self.followers.iter_mut() {
            asks.push((x.play.child, std::mem::take(&mut x.play.down_chars)));
        }
        if asks.iter().all(|a| a.1.is_empty()) {
            return;
        }
        let (Some(w), Some(person)) = (self.world.as_ref(), self.collide.person) else { return };
        // the bodies now: the census's ids by world child (the frame's start list), each posed SEAL's state now
        let mut now: Vec<crate::collide::ProbeBody> = vec![];
        for b in &self.collide.bodies {
            let Some(src) = b.src.as_ref() else {
                now.push(crate::collide::ProbeBody { id: b.id, pos: b.pos, reach: b.reach, src: None });
                continue;
            };
            let pl = if src.child == p.child { Some(&p.player) } else { self.followers.iter().find(|x| x.play.child == src.child).map(|x| &x.play.player) };
            let Some(pl) = pl else { continue };
            let sat = self.collide.satchel.get(&src.child).copied().unwrap_or(true);
            now.push(crate::collide::ProbeBody { id: b.id, pos: pl.pos, reach: b.reach, src: Some(crate::collide::BodySrc::of(src.child, pl, sat)) });
        }
        for (child, list) in asks {
            let Some(me) = self.collide.bodies.iter().find(|b| b.src.as_ref().is_some_and(|s| s.child == child)).map(|b| b.id) else { continue };
            for (set, hits) in list {
                let mut col = sim::collide::Collide::new(w, &self.engine.assets);
                col.materials = Some(&p.setup.mats);
                // the bodies whose box reaches the probe (its tail the stepped place)
                let Some((nodes, _)) = crate::collide::probe_chars(&now, &self.collide.clean, person, me, set.tail, 0.0) else {
                    self.collide.counts.probe_unposed += 1;
                    continue;
                };
                col.set_chars(nodes);
                let mut s = [set];
                col.batch(&mut p.vu0, &mut s, &[std::ptr::null()]);
                let again: Vec<([u32; 3], Vec<u8>)> = s[0].hits.iter().map(|h| (h.pos.map(f32::to_bits), h.node.clone())).collect();
                if again != hits {
                    self.collide.counts.probe_stale += 1;
                    eprintln!("[ai14] SEAL {me}'s down probe met the bodies as the frame's start had them: {} hits, {} on the frame's end bodies", hits.len(), again.len());
                }
            }
        }
    }
}

/// (lane n50) The cull for func_0054D620's bodies: past the rays' longest reach (UpdateStance's crouch probe back 1.2 x
/// |m_curr_firepos| -- about 14 on a standing SEAL -- and prone's 11.2), so no body a ray can meet is left out.
const PROBE_54D620_REACH: f32 = 32.0;

/// (lane aibody) a census SEAL's team mask as loaded
/// A SEAL's body state, weapon state and GetMaxZMotion forward speed for its state, as the follow reads its master
/// (lane ai9's for the player; lane aigoto2 every AI body's).
fn master_body(play: &crate::play::Play) -> (i32, i32, Option<f32>) {
    let player = &play.player;
    // GetMaxZMotion for the player's state (the move blends' fastest second speed: AnimSet::SetMaxMotion);
    // prone the body's, the ladder not read (None), any other state 0
    let st = player.body.stack.state as i32;
    let su = &play.setup;
    let mb = su.move_blends();
    // AnimSet::SetMaxMotion's MaxTrans1: the blend's fastest second speed over its slots up to the first unused
    let max1 = |b: usize| mb[b].iter().take_while(|a| a.ty != -1).fold(0.0f32, |m, a| if a.t1 > m { a.t1 } else { m });
    // lane ai11: prone, CZSealBody::SetMaxMotion's m_prone_max_fwd -- GetScript(27)'s DistanceScale() * m_1c (0
    // for a set without it; a weighted variant refused)
    let prone = || -> Option<f32> {
        match su.sets.get_script(su.set, 27, 0).ok()? {
            None => Some(0.0),
            Some((arch, rdr)) => {
                let c = sim::blend::ScriptRef { arch: arch as u8, rdr: rdr as u16 }.get(&su.motion)?;
                Some(c.distance_scale() * c.tune.scale)
            }
        }
    };
    let max_fwd = match st {
        0 => Some(max1(0)),
        1 => Some(max1(4)),
        2 => prone(),
        // (lane pplayer11) GetMaxZMotion's default (the air of a jump or a dive, 6; the peek; the hang; dead): 0; the
        // ladder's m_ladder_updn not read
        5 => None,
        _ => Some(0.0),
    };
    (st, player.body.kit.wep.as_ref().map_or(2, |w| w.state as i32), max_fwd)
}

fn free_team(s: &Scene, idx: usize) -> u32 {
    s.mz.as_ref().and_then(|m| m.free.as_ref()).and_then(|f| f.seals.get(idx)).map_or(0, |x| x.team)
}

/// (lane aibody) the AI bodies' counts (`[ab]`)
#[derive(Default)]
pub(crate) struct AbCounts {
    pub ticked: usize,
    pub driven: usize,
    pub idle: usize,
    /// (lane aibody25) the idle frames by body name, and the last frame each was idle
    pub idle_by: std::collections::BTreeMap<String, (usize, usize)>,
    pub ctl_refused: usize,
    pub asleep: usize,
    /// (lane aistate3) func_0057D710 made on the bodies (ai::SETANIMSET's weapon kind)
    pub weapon_taken: usize,
    /// (lane aibody20) ai::SETANIMSET's named binds asked of the driven bodies
    pub binds: usize,
    /// (lane aibody6) func_0057D710's PickVariant draws taken from the game's stream at the call
    pub weapon_draws: usize,
    /// (lane aibody6) ai::STANCE's Begin/End written on the bodies
    pub stances: usize,
    /// (lane aibody10) CZSealBody::TeleportTo on a woken body (the suspended state's pop)
    pub teleports: usize,
    /// (lane ai8) the AI map's repels that pushed a body (each one's raise made)
    pub repels: usize,
    /// (lane aibody12) CZKit::Reload asked by the reload state: began, refused by the kit (busy, no magazine)
    pub reloads: usize,
    pub reloads_not: usize,
    /// (lane aibody15) the order anims made on a body (func_00571150 true) and the frames the word held the throttles
    pub orders_made: usize,
    pub order_held: usize,
    pub said: std::collections::BTreeSet<usize>,
    /// (lane aibody19) the driven bodies whose refused frame was said
    pub frame_said: std::collections::BTreeSet<usize>,
}

/// (lane aibody2) the AI controllers awake and not refused now (the sightings' candidates).
fn f_awake(s: &Scene) -> usize {
    s.mz.as_ref().and_then(|m| m.free.as_ref()).map_or(0, |f| f.ctls.iter().filter(|k| matches!(k, Some(k) if !k.asleep && k.refused.is_none())).count())
}

/// (lane rand1) A follower body's live `rand()` (PickVariant's weighted picks, HandleLanding's) is the game's one stream:
/// taken from the mission's at the body's place in the frame and handed back after (main.rs's `rand_in`/`rand_out` for
/// the player). Before, each body drew from its own `Lcg::srand(1)`: cb-die-1 frame 0's three teammates' picks (the
/// record's PickVariant after each one's ScanTick) were off the stream.
/// (lane ai8) ComputeNextPosition's AI-map repel for body `j` this frame (`sim::play::Input::ai_repel`): its controller's
/// m_do_aimap_collide (InitAiBrain's true for a controller with no words here; mode 7 off; the follow's SIGNAL_0 and
/// dispatch carried on its words), its m_mapLoc and off-map bit as UpdateAiMapLoc leaves them at entity_pre_tick (the
/// body's place now: a cell found on the maps, traversable or within a cell of m_mapLocValid), and its alert stamp's
/// bit 0 clear. `Err`: a test that cannot be made here (m_mapLocValid not carried).
pub(crate) fn repel_in(maps: Option<&sim::aimap::AiMaps>, f: &client::mzfree::Free, j: usize, pos: [f32; 3], alive: bool, k: Option<[f32; 2]>) -> Result<Option<sim::play::AiRepel>, String> {
    let Some(maps) = maps else { return Ok(None) };
    // OnDeath's SetDoAiMapCollide(false); a SEAL with no AI controller (the player) never sets it
    let Some(c) = f.ctls.get(j).and_then(|c| c.as_ref()) else { return Ok(None) };
    if !alive || c.mode == 7 {
        return Ok(None);
    }
    let fo = f.follow.followers.get(&j);
    if !fo.is_none_or(|f| f.collide) {
        return Ok(None);
    }
    let Some(loc) = maps.location(pos) else { return Ok(None) };
    let Some(map) = maps.map(loc.map) else { return Ok(None) };
    if !map.cell(loc).is_some_and(sim::aimap::Map::traversable) {
        let valid = fo.and_then(|f| f.here).ok_or("the AI map's repel: m_mapLocValid not carried (the off-map bit on an untraversable cell)")?;
        if (valid.x as i32 - loc.x as i32).abs() > 1 || (valid.y as i32 - loc.y as i32).abs() > 1 {
            return Ok(None);
        }
    }
    let Some(cell) = map.repel_cell(loc, maps.action_offset) else { return Ok(None) };
    let [range, cap] = k.ok_or("the AI map's repel: data_0064FD18/20 not read")?;
    // no controller words: the stamp not carried -- the step refuses a push (`AiRepel::known`). (lane n50) The stamp's
    // bit 0 is read inside PrePostTick after its CollidePlayers' raises (`Mid::repel_bit0`, the collide hook's); this
    // is the frame start's, for a step without the hook
    let bit0 = fo.is_some_and(|fo| fo.alert.level & 1 != 0);
    if bit0 && std::env::var_os("N81_REPEL_GATE_EARLY").is_some() {
        return Ok(None);
    }
    Ok(Some(sim::play::AiRepel { cell, range, cap, known: fo.is_some(), bit0 }))
}

pub(crate) fn shared_rand_in(mz: &Option<client::mzanim::Mission>, p: &mut crate::play::Play) {
    if let Some(m) = mz.as_ref().filter(|m| m.free.is_some()) {
        p.player.rand = sim::ai::Lcg(m.ps.rand.state);
    }
}

pub(crate) fn shared_rand_out(mz: &mut Option<client::mzanim::Mission>, p: &crate::play::Play) {
    if let Some(m) = mz.as_mut().filter(|m| m.free.is_some()) {
        let mut g = sim::ai::Lcg(m.ps.rand.state);
        let mut n = 0u64;
        while g.0 != p.player.rand.0 && n < 4096 {
            g.rand();
            n += 1;
        }
        m.ps.rand.state = p.player.rand.0;
        m.ps.rand.draws += n;
    }
}

/// (lane ai5) What a controller left for its body this frame, by kind (`drain_fx`; lanes aistate3 .. aibody25).
#[derive(Default)]
pub(crate) struct BodyFx {
    /// CAiSReload's SetWeaponState(2) (Some) and CZKit::Reload (None), in order
    pub reload: Vec<Option<u32>>,
    /// func_00571010's order anims: (the pick's draw, kind, priority, band, state)
    pub orders: Vec<(Option<i32>, u8, u32, i32, i32)>,
    pub teleport: Option<[f32; 16]>,
    /// ai::SETANIMSET's weapon takes and their draws
    pub takes: Vec<(i32, Option<Vec<i32>>)>,
    pub spray: Option<f32>,
    /// (m_desiredState, m_desiredStance)
    pub stances: Vec<(Option<i32>, Option<i32>)>,
    /// ai::ANIMATE's pushes and ai::SETANIMSET's binds
    pub walk_anims: Vec<Result<(i32, u8), (Vec<u8>, bool)>>,
    /// the walk's read of the top blend
    pub top: Option<i32>,
}

/// (lane ai5) The scene's parts a body's set-up writes (`body_cx!`).
pub(crate) struct BodyCx<'a> {
    pub ab: &'a mut AbCounts,
    pub tlive: Option<&'a mut crate::tlist::Live>,
    pub enemy_drive: &'a mut std::collections::HashMap<usize, Drive>,
    pub blink_made: &'a std::collections::HashMap<String, f32>,
    pub combat: Option<&'a crate::combat::Combat>,
    /// the tick's dT (a replay's), and an asleep body's
    pub tick_dt: Option<f32>,
    pub asleep_dt: f32,
    /// (lane n50) HandleBloodDrip's texture count (`Scene::blood_textures`)
    pub blood_textures: Option<usize>,
}

/// (lane ai5) What a body's PreTick reads of its controller's frame (`Scene::body_pre_in`).
pub(crate) struct PreIn<'a> {
    /// the controller's PreTick answer: asleep, dozing or held
    pub sleep: Option<bool>,
    pub lod: Option<Result<sim::aipose::Lod, String>>,
    pub steps: Option<bool>,
    /// its out, or the out the walk dropped after its PreTick
    pub out: Option<&'a sim::followai::Out>,
    pub stopped: Option<&'a sim::followai::Out>,
    /// dozing under the suspended state
    pub dozing: bool,
    /// a follower behind an AI master (the trace's words)
    pub fol: Option<&'a str>,
    pub refused: Option<&'a String>,
}

/// (lane n50) A tick take that is func_005605A0(kind 1)'s draw first ([`sim::aitask::Effect::TickKind1`]): the weapon
/// it picks is known only once drawn, in the body's Tick ([`Scene::tick_take`]).
pub(crate) const KIND1_DRAW: i32 = i32::MIN;

/// (lane ai5) Controller `j`'s effects for its body taken off it (the rest kept); `keep_tick`: CSealCtrlAi::Tick's band
/// takes (`TickTake`) left on it for the body's Tick, else handed back as the second.
pub(crate) fn drain_fx(f: &mut client::mzfree::Free, j: usize, keep_tick: bool) -> Option<(BodyFx, Vec<i32>)> {
    let walk_ok = f.follow.walk_ok.contains(&j);
    let c = f.ctls.get_mut(j)?.as_mut()?;
    let mut bf = BodyFx::default();
    let mut tt = vec![];
    c.effects.retain(|e| match e {
        sim::aitask::Effect::TakeWeapon(w, d) => {
            bf.takes.push((*w, d.clone()));
            false
        }
        sim::aitask::Effect::TickTake(w) => {
            if keep_tick {
                return true;
            }
            tt.push(*w);
            false
        }
        sim::aitask::Effect::TickKind1 => {
            if keep_tick {
                return true;
            }
            tt.push(KIND1_DRAW);
            false
        }
        // (lane aibody6) ai::STANCE's Begin: DoSetStance's m_desiredState and SetDesiredStance's m_desiredStance
        // (forced, the timer infinite); its End: SetDesiredStance(2, 0, true) -- the peek none
        sim::aitask::Effect::BodyStance { state, peek } => {
            bf.stances.push((*state, Some(*peek)));
            false
        }
        // (lane ai24) the pursuit's SetStance: the state alone
        sim::aitask::Effect::BodyState(st) => {
            bf.stances.push((Some(*st), None));
            false
        }
        sim::aitask::Effect::Spray(t) => {
            bf.spray = Some(*t);
            false
        }
        sim::aitask::Effect::StanceEnd => {
            bf.stances.push((None, Some(2)));
            false
        }
        // (lane aibody9) CAiSSuspended::OnSignal(1)'s TeleportTo(&m_matrix) on the body
        sim::aitask::Effect::Teleport(m) => {
            bf.teleport = Some(*m);
            false
        }
        // (lane aibody12) CAiSReload's SetWeaponState(2) and CZKit::Reload on the body
        sim::aitask::Effect::WeaponState(ws) => {
            bf.reload.push(Some(*ws));
            false
        }
        sim::aitask::Effect::KitReload => {
            bf.reload.push(None);
            false
        }
        // (lane aibody15) func_00571010 past its band test: func_00571150 on the body
        sim::aitask::Effect::OrderAnim { draw, kind, pri, band, state } => {
            bf.orders.push((*draw, *kind, *pri, *band, *state));
            false
        }
        // (a CQB anim or one of unknown kind refused its controller in the walk)
        sim::aitask::Effect::PlayAnim { anim, cqb, stance } => {
            if *cqb == Some(false) && walk_ok {
                bf.walk_anims.push(Ok((*anim, *stance)));
            }
            false
        }
        // (lane aibody20) CTSetAnimSet::Tick's func_0058C4B0 on the body, in the walk's slot
        sim::aitask::Effect::AnimSet { set: Some(n), keep } => {
            bf.walk_anims.push(Err((n.clone(), *keep)));
            false
        }
        // (lane aibody25) CAiSScript::OnSignal(2)/(3)'s own binds (m_530 with the set kept aside; m_78 back):
        // an empty name in the walk's slot, `keep` true for the aside
        sim::aitask::Effect::ScriptSetAside => {
            bf.walk_anims.push(Err((vec![], true)));
            false
        }
        sim::aitask::Effect::ScriptSetBack => {
            bf.walk_anims.push(Err((vec![], false)));
            false
        }
        _ => true,
    });
    // (lane aibody10) CZSealBody::TeleportTo's func_00525200: the body's snake path's points cleared (an AI master's
    // m_snakePath; m_snake_path, its switch, kept)
    if bf.teleport.is_some()
        && let Some(mf) = f.follow.ai_masters.get_mut(&j)
    {
        mf.snake.clear();
    }
    Some((bf, tt))
}
