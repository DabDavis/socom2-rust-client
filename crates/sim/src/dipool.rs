//! Lane sense3: the visibility tests' request pool -- seal_dipool.h's `CDiPool` (OVL1 bss 0x44D5E0, SOCOM 1's
//! CDiPool): the sensor rays the AIs ask for (`RequestRay`: from the viewer's head, `GetHeadPosW`, to the
//! target's neck, `GetNeckPosW`, a target slot's request made or re-aimed), the attack's done requests
//! (`SensorPreTick`'s Request1: state 2, the frame's count `m_34` stepped), the frame's registration
//! (`target_pretick`, func_0060BC40 at 4.8: the first `m_count` (6) live requests in list order -- each a
//! DiIntersect, aged by the frame's dT; the rest aged too), the answer taken by the target's SensorTick
//! (`SensorDirRegistered` / `SensorDirTake` / `SensorDirAge`: state 1, the DiIntersect's hits handed to
//! func_0060AA20 with the request's age), and the frame's settling (`target_post_tick`, func_0060B8F0 at
//! 10.6: the done and dropped requests put back on the free list, a registered one let go of its
//! DiIntersect, one without counted down).
//!
//! The world's answer: each registered request is a ray set (`RegIntersectDelayed`: type 2, the mask
//! every region, its tail and tip copied) with **character hits off** (`SetCharacterHits(false)`: the
//! SEALs' bodies are not met -- no `[ai] V` hit of the records names a SEAL's node) ignoring the viewer's
//! node, answered by the world's delayed batch in the frame ([`crate::collide::Collide::batch`]).
//!
//! Requests live in an arena: a request is never deleted while the mission runs (only CloseDiPool's
//! DeleteAll), so its arena index is the record's address ordinal (`[sn] P`'s `k`, 1-based).

use std::collections::VecDeque;

pub type P = [f32; 3];

/// Each of the pool's six DiIntersects holds 32 hits (fts_ovl2statics.cpp's constructor: `DiIntersect(32)` built in
/// place in the malloc'd block).
pub const HITS: usize = 32;

/// A request (`CDiPool::dir`).
#[derive(Clone, Debug, PartialEq)]
pub struct Req {
    /// 0 free, 1 dropped, 2 done, 3 new, 4 registered
    pub state: u8,
    pub tail: P,
    pub tip: P,
    /// its DiIntersect's (-1 none; counted down below -1 while it waits registered without one)
    pub index: i32,
    pub limited: bool,
    pub age: f32,
    /// whose test it is (the viewer's entity id; 0 none)
    pub ent: u32,
    /// m_2c: the target's node (the target's entity id here; 0 none)
    pub node: u32,
    /// m_30: the target (entity id; 0 none)
    pub target: u32,
}

impl Req {
    /// `CNewDiDir`: the state, whose test, the two words and the limit zeroed -- the rest (place, index,
    /// age) left as the allocator's: every path that reads them writes them first.
    fn new() -> Req {
        Req { state: 0, tail: [0.0; 3], tip: [0.0; 3], index: -1, limited: false, age: 0.0, ent: 0, node: 0, target: 0 }
    }
}

/// `CDiPool` (the fields a written function touches).
#[derive(Clone, Debug)]
pub struct Pool {
    pub reqs: Vec<Req>,
    /// m_used: the requests in use, in list order (arena indices)
    pub used: Vec<usize>,
    /// m_free: put back at the back, taken from the front
    pub free: VecDeque<usize>,
    /// m_count: the DiIntersects (6)
    pub count: i32,
    /// m_8: the attack's done requests a frame (2)
    pub attack_max: i32,
    /// m_limitedMax (1)
    pub limited_max: i32,
    pub registered: i32,
    /// m_34: the attack's requests this frame
    pub attacks: i32,
    pub limited_used: i32,
}

impl Default for Pool {
    /// `__sinit_fts_ovl2statics.cpp`'s: six DiIntersects, 2 and 1 at +8/+0xC.
    fn default() -> Pool {
        Pool { reqs: vec![], used: vec![], free: VecDeque::new(), count: 6, attack_max: 2, limited_max: 1, registered: 0, attacks: 0, limited_used: 0 }
    }
}

/// A registered request's ray as the world is asked it (`RegIntersectDelayed` + `RegIgnoreNodeDelayed`).
#[derive(Clone, Debug, PartialEq)]
pub struct Ray {
    /// the DiIntersect's index (0..count)
    pub index: usize,
    /// the request (arena index)
    pub req: usize,
    pub tail: P,
    pub tip: P,
    /// the node ignored: the viewer's (entity id; 0 none)
    pub ignore: u32,
}

impl Pool {
    /// `GetRequest`: off the free list's front, or a new one.
    fn get(&mut self) -> usize {
        match self.free.pop_front() {
            Some(k) => k,
            None => {
                self.reqs.push(Req::new());
                self.reqs.len() - 1
            }
        }
    }

    /// `CDirList::Free`: reset (state 0, m_2c 0) and put back.
    fn put_back(&mut self, k: usize) {
        self.reqs[k].state = 0;
        self.reqs[k].node = 0;
        self.free.push_back(k);
    }

    /// `RequestRay(slot, eye, pos, viewer, node, target)`: a target slot's ray (0 none, else the arena index + 1):
    /// a request made, set up (state 3, no DiIntersect, unaged) and listed when the slot holds none, else its own
    /// re-aimed (tail, tip, node, target; the limit cleared -- state, index and age kept).
    pub fn request(&mut self, slot: &mut usize, eye: P, pos: P, viewer: u32, node: u32, target: u32) {
        if *slot == 0 {
            let k = self.get();
            let d = &mut self.reqs[k];
            d.tail = eye;
            d.tip = pos;
            d.state = 3;
            d.index = -1;
            d.age = 0.0;
            d.ent = viewer;
            d.node = node;
            d.limited = false;
            d.target = target;
            self.used.push(k);
            *slot = k + 1;
        } else {
            let d = &mut self.reqs[*slot - 1];
            d.tail = eye;
            d.tip = pos;
            d.node = node;
            d.limited = false;
            d.target = target;
        }
    }

    /// `SensorPreTick`'s Request1 (when AttackTick answers true under `attack_budget`): a request taken, set up
    /// done for the entity (func_005CC100: state 2, m_ent, m_2c 0, the limit and m_30 0) and listed first; m_34 stepped.
    pub fn request_done(&mut self, ent: u32) {
        let k = self.get();
        let d = &mut self.reqs[k];
        d.state = 2;
        d.ent = ent;
        d.node = 0;
        d.limited = false;
        d.target = 0;
        // func_005CC0D0 (unwritten out-of-line, named push_back in the decomp's note) puts it at the list's FRONT:
        // sn3-meet6A's `[sn] P b` lines have every attack request first, ahead of the older rays
        self.used.insert(0, k);
        self.attacks += 1;
    }

    /// AttackTick's budget flag: `m_8 - m_34 > 0`.
    pub fn attack_budget(&self) -> bool {
        self.attack_max - self.attacks > 0
    }

    /// `dir::Drop` on a target's slot (SensorPreTick's unperceived enemy, the target list's removal in
    /// seal_sensors.cpp: `if (d) d->Drop(); slot = 0`): marked for the post-tick, its DiIntersect let go.
    pub fn drop(&mut self, slot: &mut usize) {
        if *slot != 0 {
            let d = &mut self.reqs[*slot - 1];
            d.state = 1;
            d.index = -1;
        }
        *slot = 0;
    }

    /// `CDiPool::Release` (CleanupDiPool): an entity's live requests dropped.
    pub fn release(&mut self, ent: u32) {
        for &k in &self.used {
            let d = &mut self.reqs[k];
            if d.ent == ent && d.state != 0 {
                d.state = 1;
                d.index = -1;
            }
        }
    }

    /// `CDiPool::PreTick(dT)` (target_pretick): the first `count` live requests in list order each given a
    /// DiIntersect and registered with the world (`reg` answers RegIntersectDelayed: false for -1, the world's 256
    /// delayed sets full -- the request then holds none); a limited one only within the frame's budget; a done one
    /// counted, not registered; the requests after the walk aged. The rays registered, in order.
    pub fn pre_tick(&mut self, dt: f32, reg: &mut dyn FnMut(&Ray) -> bool) -> Vec<Ray> {
        let mut n = 0;
        let mut k = 0usize;
        let mut out = vec![];
        let mut i = 0;
        while n < self.count && i < self.used.len() {
            let q = self.used[i];
            i += 1;
            let st = self.reqs[q].state;
            if st == 1 || st == 4 {
                continue;
            }
            if self.reqs[q].limited {
                if self.limited_used >= self.limited_max {
                    continue;
                }
                self.limited_used += 1;
            }
            n += 1;
            if st == 2 {
                continue;
            }
            let d = &mut self.reqs[q];
            d.index = k as i32;
            k += 1;
            d.state = 4;
            d.age += dt;
            let ray = Ray { index: d.index as usize, req: q, tail: d.tail, tip: d.tip, ignore: d.ent };
            if reg(&ray) {
                out.push(ray);
            } else {
                d.index = -1;
            }
        }
        self.registered = n;
        for &q in &self.used[i..] {
            self.reqs[q].age += dt;
        }
        out
    }

    /// `SensorDirRegistered` + `SensorDirTake` + `SensorDirAge` on a target's slot (SensorTick): a registered
    /// request's answer taken -- the slot cleared, the request dropped; `Some(Some((DiIntersect, age)))` when it
    /// held one, `Some(None)` when not (no visibility worked out), `None` when the slot's request is not
    /// registered (or there is none).
    pub fn take(&mut self, slot: &mut usize) -> Option<Option<(usize, f32)>> {
        if *slot == 0 || self.reqs[*slot - 1].state != 4 {
            return None;
        }
        let d = &mut self.reqs[*slot - 1];
        *slot = 0;
        d.state = 1;
        Some((d.index >= 0).then(|| (d.index as usize, d.age)))
    }

    /// `CDiPool::PostTick` (target_post_tick): the done and dropped put back (in list order, each at the free
    /// list's back); a registered request let go of its DiIntersect, or counted down when it holds none; the
    /// frame's limited and attack counts cleared.
    pub fn post_tick(&mut self) {
        let mut keep = Vec::with_capacity(self.used.len());
        let used = std::mem::take(&mut self.used);
        for q in used {
            let st = self.reqs[q].state;
            if st == 2 || st == 1 {
                self.put_back(q);
            } else {
                if st == 4 {
                    let d = &mut self.reqs[q];
                    if d.index >= 0 {
                        d.index = -1;
                    } else {
                        d.index -= 1;
                    }
                }
                keep.push(q);
            }
        }
        self.used = keep;
        self.limited_used = 0;
        self.attacks = 0;
    }
}

/// `CZSealBody::GetNeckPosW` / `GetHeadPosW` / `GetTargetPosW`: the part's place in the body
/// (`PartInSpace(part, 0, out, 0)`) through the node's matrix (`m_node->m_matrix.Transform(out, 1)`).
pub fn part_w(parts: &crate::pose::Parts, vu0: &mut crate::body::Vu0, m: &[f32; 16], name: &str) -> Result<P, &'static str> {
    let id = crate::pose::named(parts, name).ok_or("the body lacks the part")?;
    let (p, _) = parts.part_in_space(vu0, id, None)?;
    Ok(crate::throw::transform(m, p))
}
