//! Lane sense: every entity's target list (ent_target.cpp, OVL1 0x2A0120-0x2A250F) computed from the
//! entities' state -- CEntity::UpdateTargetList (PreTickAll's, each frame before the PreTicks): the
//! entities dropped from the lists first (std::remove, the order kept), else the ones added (each a
//! tick of its own: pushed at the back of every list that is kept, seen at once), else the round robin
//! -- every kept list's targets seen again (OnUpdateTargetList: rebuilt in m_target_inc's order when
//! its count changed, else each target's vector and squared distance anew and the run that fell out of
//! order marked) and sorted, nearest first, only for the entities in the slice (rrTargetListCount of
//! them from rrTargetListFirst on, the first SEAL every tick, the slice one further for each entity in
//! it whose list needed no sort). The sort is MSL's (the decomp's include/algorithm: the selection sort
//! for 20 or fewer, else the partition with this instance's own static shuffle) -- not stable: ties go
//! as its swaps leave them.
//!
//! What a target knows besides its place (visibility, awareness, the flags) is kept on the target and
//! survives the walks as the game's does: CTarget::Update forgets only m_unk20/24/28 and flags 0xF00,
//! and only when the target's entity changed (a rebuild's resize keeps the old slots).
//!
//! Held to socom-port lane sense's `[sn]` trace (PLAT_SN_TRACE=1: `U`/`N`/`E`/`I` before each
//! UpdateTargetList, `o` per OnUpdateTargetList, `u`/`L` after) and to the `[ai] <id> T` lines' order
//! and distances (`tests/tlist_record.rs`).
use std::collections::HashMap;

pub const ENT_TYPE_SEAL: i32 = 2;

/// An entity as the target lists read it (CEntity's m_id, m_type, m_update_targetlist,
/// m_include_in_targetlist, m_isAlive, m_team, m_posW, m_max_target_range_sq).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ent {
    pub id: u32,
    pub ty: i32,
    pub upd: bool,
    pub inc: bool,
    pub alive: bool,
    pub team: u32,
    pub pos: [f32; 3],
    pub max_range_sq: f32,
}

/// CTarget (0x30 bytes): what an entity knows of another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tgt {
    /// m_ent's id, 0 for none
    pub id: u32,
    pub vec: [f32; 3],
    pub dist_sq: f32,
    pub dist: f32,
    pub visibility: f32,
    /// m_aware: the constructor leaves it to the stack on the PS2; 0 under Z_PORT (decomp 50e4be826)
    pub aware: f32,
    pub unk20: f32,
    pub unk24: f32,
    /// m_unk28: a sensor ray pending
    pub ray: bool,
    pub flags: u32,
}

impl Tgt {
    /// CTarget::Update (zentity.h's inline): the vector from `me` to the target, its square, the range
    /// stale; a new entity forgets m_unk20/24/28 and flags 0xF00.
    pub fn update(&mut self, me: [f32; 3], id: u32, at: [f32; 3]) {
        self.vec = [at[0] - me[0], at[1] - me[1], at[2] - me[2]];
        self.dist_sq = self.vec[0] * self.vec[0] + self.vec[1] * self.vec[1] + self.vec[2] * self.vec[2];
        self.flags &= !1;
        if self.id != id {
            self.id = id;
            self.unk20 = 0.0;
            self.unk24 = 0.0;
            self.ray = false;
            self.flags &= !0xF00;
        }
    }

    /// CTarget::GetRange: the square root once (flag bit 0).
    pub fn range(&mut self) -> f32 {
        if self.flags & 1 == 0 {
            self.dist = self.dist_sq.sqrt();
            self.flags |= 1;
        }
        self.dist
    }
}

/// MSL's std::sort (the decomp's include/algorithm) over `v` by `less`, with the instance's static
/// shuffle (-4 at load).
pub fn msl_sort<T, F: Fn(&T, &T) -> bool + Copy>(v: &mut [T], less: F, shuffle: &mut i32) {
    fn sort132<T, F: Fn(&T, &T) -> bool>(v: &mut [T], a1: usize, a2: usize, a3: usize, less: &F) {
        let b1 = !less(&v[a3], &v[a1]);
        let b2 = !less(&v[a2], &v[a3]);
        if b1 && b2 {
            return;
        }
        if !b1 && !b2 {
            v.swap(a1, a2);
            return;
        }
        if less(&v[a2], &v[a1]) {
            v.swap(a1, a2);
        }
        if b1 {
            v.swap(a2, a3);
        } else {
            v.swap(a1, a3);
        }
    }
    fn selection<T, F: Fn(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, less: &F) {
        if first == last {
            return;
        }
        let stop = last - 1;
        let mut f = first;
        while f < stop {
            let mut i = f;
            for k in f + 1..last {
                if less(&v[k], &v[i]) {
                    i = k;
                }
            }
            if i != f {
                v.swap(i, f);
            }
            f += 1;
        }
    }
    fn sort<T, F: Fn(&T, &T) -> bool>(v: &mut [T], mut first: usize, mut last: usize, less: &F, sh: &mut i32) {
        loop {
            let mut len = last as i32 - first as i32;
            if len <= 1 {
                return;
            }
            if len <= 20 {
                selection(v, first, last, less);
                return;
            }
            let mut i1 = first + (len / 4 + *sh % 5) as usize;
            *sh += 1;
            if *sh >= 5 {
                *sh = -4;
            }
            len *= 3;
            let mut m = first + (len / 4 + *sh % 5) as usize;
            *sh += 1;
            if *sh >= 5 {
                *sh = -4;
            }
            let j = last - 1;
            sort132(v, i1, m, j, less);
            i1 = first;
            m = j;
            while less(&v[i1], &v[j]) {
                i1 += 1;
            }
            loop {
                m -= 1;
                if !(i1 != m && !less(&v[m], &v[j])) {
                    break;
                }
            }
            if i1 < m {
                v.swap(i1, m);
                i1 += 1;
                loop {
                    while less(&v[i1], &v[j]) {
                        i1 += 1;
                    }
                    loop {
                        m -= 1;
                        if less(&v[m], &v[j]) {
                            break;
                        }
                    }
                    if i1 >= m {
                        break;
                    }
                    v.swap(i1, m);
                    i1 += 1;
                }
            }
            if i1 == first {
                v.swap(i1, j);
                i1 += 1;
                m = last;
                m -= 1;
                if !less(&v[first], &v[m]) {
                    while i1 != last && !less(&v[first], &v[i1]) {
                        i1 += 1;
                    }
                    if i1 < m {
                        v.swap(i1, m);
                    }
                }
                if i1 < m {
                    loop {
                        while !less(&v[first], &v[i1]) {
                            i1 += 1;
                        }
                        loop {
                            m -= 1;
                            if !less(&v[first], &v[m]) {
                                break;
                            }
                        }
                        if i1 >= m {
                            break;
                        }
                        v.swap(i1, m);
                        i1 += 1;
                    }
                }
                first = i1;
                continue;
            }
            if i1 - first < last - i1 {
                sort(v, first, i1, less, sh);
                first = i1;
            } else {
                sort(v, i1, last, less, sh);
                last = i1;
            }
        }
    }
    let n = v.len();
    sort(v, 0, n, &less, shuffle);
}

/// SOCOM 1's round robin (CRobin, ent_target.cpp).
#[derive(Clone, Copy, Debug, Default)]
struct Robin {
    first: i32,
    last: i32,
    count: i32,
    size: i32,
    wrap: i32,
}

impl Robin {
    fn setup(first: i32, count: i32, size: i32) -> Robin {
        let last = first + count;
        let wrap = if count >= size {
            count
        } else if last > size {
            last - size
        } else {
            0
        };
        Robin { first, last, count, size, wrap }
    }
    fn in_slice(&self, i: i32) -> bool {
        i < self.wrap || (i >= self.first && i < self.last)
    }
    fn next(&self) -> i32 {
        let n = self.first + self.count;
        if self.wrap > 0 {
            0
        } else if n >= self.size {
            if self.size == 0 { 0 } else { n % self.size }
        } else {
            n
        }
    }
}

/// Which branch an UpdateTargetList took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Removed,
    Added,
    Robin,
}

/// One OnUpdateTargetList: the entity, its sort flag, its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnUpdate {
    pub id: u32,
    pub force: bool,
    pub sort: bool,
    pub sorted: bool,
}

/// The target lists' statics and every entity's list.
#[derive(Clone, Debug)]
pub struct Lists {
    /// m_target_inc, m_target_add, m_target_rem (ids, in order)
    pub inc: Vec<u32>,
    pub add: Vec<u32>,
    pub rem: Vec<u32>,
    pub rr_first: i32,
    pub rr_count: i32,
    /// the sort instance's static shuffle
    pub shuffle: i32,
    pub targets: HashMap<u32, Vec<Tgt>>,
}

impl Default for Lists {
    fn default() -> Self {
        Lists { inc: vec![], add: vec![], rem: vec![], rr_first: 0, rr_count: 3, shuffle: -4, targets: HashMap::new() }
    }
}

impl Lists {
    pub fn list(&self, id: u32) -> &[Tgt] {
        self.targets.get(&id).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// CEntity::SetUpdateTargetList's drop: the list emptied (the flag itself is the entity's).
    pub fn set_update(&mut self, id: u32, was: bool, on: bool) {
        if on != was && !on {
            self.targets.entry(id).or_default().clear();
        }
    }

    /// CEntity::SetIncludeInTargetList (the flag itself is the entity's).
    pub fn set_include(&mut self, id: u32, was: bool, on: bool) {
        if on == was {
            return;
        }
        if on {
            self.rem.retain(|&x| x != id);
            if !self.inc.contains(&id) {
                self.add.push(id);
            }
        } else {
            self.rem.push(id);
            self.add.retain(|&x| x != id);
        }
    }

    /// CEntity::OnUpdateTargetList(force, sort) for `me`; `pos` every entity's place by id.
    pub fn on_update(&mut self, me: &Ent, force: bool, sort: bool, pos: &HashMap<u32, [f32; 3]>) -> Result<bool, String> {
        let n = if me.inc { self.inc.len().wrapping_sub(1) } else { self.inc.len() };
        let targets = self.targets.entry(me.id).or_default();
        let rebuild = force || n != targets.len();
        let mut changed = false;
        let mut last = targets.len();
        let at = |id: u32| pos.get(&id).copied().ok_or_else(|| format!("entity {id}'s place"));
        if rebuild {
            let others = self.inc.iter().filter(|&&i| i != me.id).count();
            if others != n {
                return Err(format!("entity {}: {others} others in m_target_inc for a list of {n} (the walk overruns)", me.id));
            }
            targets.resize(n, Tgt::default());
            let mut k = 0;
            for &i in &self.inc {
                if i != me.id {
                    targets[k].update(me.pos, i, at(i)?);
                    k += 1;
                }
            }
            last = targets.len();
            changed = true;
        } else {
            let mut prev = 0.0f32;
            let mut t = 0;
            while t < targets.len() {
                let id = targets[t].id;
                targets[t].update(me.pos, id, at(id)?);
                let d = targets[t].dist_sq;
                changed = d < prev && d < me.max_range_sq;
                if changed {
                    t += 1;
                    last = t;
                    break;
                }
                prev = targets[t].dist_sq - 100.0;
                t += 1;
            }
            while t < targets.len() {
                let id = targets[t].id;
                targets[t].update(me.pos, id, at(id)?);
                t += 1;
                let c = &targets[t - 1];
                if c.dist_sq < prev && c.dist_sq < me.max_range_sq {
                    last = t;
                }
            }
        }
        if sort && changed {
            msl_sort(&mut targets[..last], |a: &Tgt, b: &Tgt| a.dist_sq < b.dist_sq, &mut self.shuffle);
            return Ok(true);
        }
        Ok(false)
    }

    /// CEntity::UpdateTargetList: `ents` m_list in order.
    pub fn update(&mut self, ents: &[Ent]) -> Result<(Branch, Vec<OnUpdate>), String> {
        if !self.rem.is_empty() {
            let rem = std::mem::take(&mut self.rem);
            for e in ents {
                if let Some(t) = self.targets.get_mut(&e.id) {
                    t.retain(|x| !rem.contains(&x.id));
                }
            }
            for r in &rem {
                self.inc.retain(|x| x != r);
            }
            return Ok((Branch::Removed, vec![]));
        }
        let pos: HashMap<u32, [f32; 3]> = ents.iter().map(|e| (e.id, e.pos)).collect();
        if !self.add.is_empty() {
            let add = std::mem::take(&mut self.add);
            for e in ents {
                if !e.upd {
                    continue;
                }
                for &j in &add {
                    if e.id != j {
                        let mut t = Tgt::default();
                        t.update(e.pos, j, *pos.get(&j).ok_or_else(|| format!("entity {j}'s place"))?);
                        self.targets.entry(e.id).or_default().push(t);
                    }
                }
            }
            self.inc.extend(add);
            return Ok((Branch::Added, vec![]));
        }
        let mut robin = Robin::setup(self.rr_first, self.rr_count, ents.len() as i32);
        let mut seal_seen = false;
        let mut out = vec![];
        for (i, e) in ents.iter().enumerate() {
            let mut inn = robin.in_slice(i as i32);
            if !inn && !seal_seen && e.ty == ENT_TYPE_SEAL {
                seal_seen = true;
                inn = true;
            }
            let mut sorted = false;
            if e.upd {
                sorted = self.on_update(e, false, inn, &pos)?;
                out.push(OnUpdate { id: e.id, force: false, sort: inn, sorted });
            }
            if inn && !sorted {
                robin = Robin::setup(robin.first, robin.count + 1, robin.size);
            }
        }
        self.rr_first = robin.next();
        Ok((Branch::Robin, out))
    }

    /// CEntity::CountAwareness: per entity, how many live list-keeping enemies hold it aware (flag 0x200).
    pub fn count_awareness(&self, ents: &[Ent]) -> HashMap<u32, u32> {
        let mut c: HashMap<u32, u32> = ents.iter().map(|e| (e.id, 0)).collect();
        let team: HashMap<u32, u32> = ents.iter().map(|e| (e.id, e.team)).collect();
        for e in ents {
            if e.alive && e.upd {
                for t in self.list(e.id) {
                    if t.flags & 0x200 != 0 && team.get(&t.id).copied().unwrap_or(0) & e.team == 0 {
                        *c.entry(t.id).or_default() += 1;
                    }
                }
            }
        }
        c
    }
}
