//! (lane n6) The LOCAL SEAL's outgoing state (N3's second half, step 4): `UpdateLocalSeal` (fts_net_seal.cpp, OVL1
//! 0x2BD640) filling the SealState object from the SEAL, then DME choosing which of its fields an update sends
//! (`func_0061A488` per field: held back while `pnSent + nInterval >= CurrentNetTime`, sent only if changed --
//! `func_0061B2A0`'s byte compare, or the schedule's compare function: the position's `func_002BD270`).
//!
//! UpdateLocalSeal runs at the end of `CSealCtrl::Tick` (seal_control.cpp), inside the body's Tick: the place is the
//! node's as the last PrePostTick left it (m_posW, not yet this frame's step), the heading the node's z row
//! (`10430.06 * atan2f(dir.x, dir.z)` through `short`), the three controls the controller's throttles 0, 2, 1 as
//! bytes (`127 * saturate(t)`, truncated), the weapon state, the desired state and stance, the vertical aim
//! (`m_228`, else the aim goal's y, times 128). The object goes out with the frame's `zNetUpdate`, after the
//! entities have ticked.
//!
//! Written here: those fields ([`Local`], [`Local::write`]) and the selection ([`Fields::select`]). The SEAL's own state
//! is the caller's: the local SEAL's sim is not held whole on the LAN records yet, so `tests/local.rs` feeds it from
//! the instance's own `[sim]` lines for its player -- the encode path from SEAL state to the wire is what is computed.
//! (lane n20) The shots counter too (`m_220`, [`Local::fire`]). The other fields (the stats' shorts, the health bytes,
//! the network life, the killer, the item, the unit, the team, the controller's word, the type, the name, the weapons)
//! are not written here: their sources are
//! the stats, the kit and the persona, none of which the `[sim]` lines carry.

/// A SealState field's place in the object, its size and the schedule's change test (fts_net_seal.cpp:499-536).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub id: u8,
    pub offset: usize,
    pub size: usize,
}

/// The fields [`Local::write`] computes: x, y, z, the heading, the three controls, the weapon state, the desired state
/// and stance, the vertical aim.
pub const COMPUTED: [Field; 22] = [
    Field { id: 0, offset: 0x0, size: 4 },
    Field { id: 1, offset: 0x4, size: 4 },
    Field { id: 2, offset: 0x8, size: 4 },
    Field { id: 3, offset: 0x64, size: 2 },
    Field { id: 10, offset: 0x7a, size: 1 },
    Field { id: 11, offset: 0x7b, size: 1 },
    Field { id: 12, offset: 0x7c, size: 1 },
    Field { id: 13, offset: 0x7e, size: 1 },
    Field { id: 14, offset: 0x7f, size: 1 },
    Field { id: 15, offset: 0x80, size: 1 },
    Field { id: 31, offset: 0x7d, size: 1 },
    Field { id: 32, offset: 0x8b, size: 1 },
    Field { id: 26, offset: 0x8a, size: 1 },
    Field { id: 27, offset: 0x66, size: 2 },
    Field { id: 17, offset: 0x82, size: 1 },
    Field { id: 18, offset: 0x83, size: 1 },
    Field { id: 19, offset: 0x84, size: 1 },
    Field { id: 20, offset: 0x85, size: 1 },
    Field { id: 21, offset: 0x86, size: 1 },
    Field { id: 22, offset: 0x87, size: 1 },
    Field { id: 24, offset: 0x76, size: 2 },
    Field { id: 25, offset: 0x89, size: 1 },
];

/// (lane n20) One of the kit's items as UpdateLocalSeal reads it: its EQUIP id (-1 none), its fire mode, its ten
/// magazines' rounds.
#[derive(Clone, Copy, Debug)]
pub struct KitItem {
    pub id: i32,
    pub fire_mode: i32,
    pub reloads: [i32; 10],
}

/// `CZKit::wrap` (kit.h): -1 when `index == n` or `n == 0` (the callers then index `m_item[-1]`).
fn kit_wrap(index: i32, n: i32) -> i32 {
    if index == n || n == 0 {
        return -1;
    }
    let mut i = index;
    while i >= n {
        i -= n;
    }
    while i < 0 {
        i += n;
    }
    i
}

/// (lane n20) UpdateLocalSeal's item and fire mode from the kit (`m_selected_item`, the items): `m_66 =
/// (unsigned char)GetCurItemEnum()` -- the item at `unwrap(m_selected_item, FIREMODE_CURRENT)`, a launcher under a mode
/// past AUTOFIRE taking the first item of that kind with rounds (`FindItemWithAmmo`), 255 with none -- and `m_8a =
/// GetCurFireMode()`, `m_firemode[m_selected_item]` unwrapped. `None` where the game reads outside the items
/// (`wrap`'s -1, a selection past the count): not this kit's to say.
pub fn kit_current(items: &[KitItem], selected: i32) -> Option<(u8, u8)> {
    let n = items.len() as i32;
    let fire_mode = items.get(usize::try_from(selected).ok()?)?.fire_mode as u8;
    let i = kit_wrap(selected, n);
    let mut at = usize::try_from(i).ok()?;
    let fm = items[at].fire_mode;
    if items[at].id >= 0 && gamez::chars::fire_class(items[at].id as u8) == 4 && fm > 3 {
        if let Some(j) = items.iter().position(|x| x.id == fm && x.reloads.iter().any(|&r| r > 0)) {
            at = j;
        }
    }
    let id = if items[at].id < 0 { 255 } else { items[at].id as u8 };
    Some((id, fire_mode))
}

/// The local SEAL's state UpdateLocalSeal reads for [`COMPUTED`].
#[derive(Clone, Debug, Default)]
pub struct Local {
    /// m_posW (the node's place as the last PrePostTick left it)
    pub pos: [f32; 3],
    /// the node's rotation (its matrix's z row is `m_20`)
    pub quat: [f32; 4],
    /// the controller's m_throttle[0..3] (`m_8`, `m_c`, `m_10`, ...)
    pub throttle: [f32; 4],
    /// m_weapon_state (GetWeaponState masks bit 4)
    pub weapon_state: u8,
    pub desired_state: i32,
    pub desired_stance: i32,
    /// m_228 (the aim's pitch a remote's update left; 0: none) and m_aim_goal.y
    pub m_228: f32,
    pub aim_goal_y: f32,
    /// (lane n20) The body's health by part (`m_ffc[0..6]`), their full values (`m_1014`), the last killer's id and
    /// the death's kind (`m_fc0`).
    pub health: [f32; 6],
    pub health_max: [f32; 6],
    pub last_killer: u32,
    pub death_kind: i32,
    /// (lane n20) `m_66` and `m_8a`: the current item and its fire mode ([`kit_current`]).
    pub cur_item: u8,
    pub fire_mode: u8,
    /// (lane n20) m_220 (`m_fire_count`): the local shots counted by `SaveFireMessage`, 0 at creation.
    pub fire_count: u8,
}

/// `_saturate(&v, lo, hi)`.
fn saturate(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// A float converted to a signed byte as MW's `cvt.w.s` then the store does: truncated toward zero, the low byte kept.
fn to_s8(v: f32) -> u8 {
    (v as i32) as u8
}

impl Local {
    /// The node's z row (`m_node->m_20`) from its quaternion (gamez's quat_to_matrix, the body's).
    pub fn node_z(&self) -> [f32; 3] {
        let mut m = gamez::chars::IDENTITY;
        gamez::chars::quat_to_matrix(&self.quat, &mut m);
        [m[8], m[9], m[10]]
    }

    /// `(short)(10430.06f * atan2f(dir.x, dir.z))`.
    pub fn heading(&self) -> i16 {
        let d = self.node_z();
        (10430.06f32 * d[0].atan2(d[2])) as i32 as i16
    }

    /// (lane n20) `SaveFireMessage` (fts_remote.cpp, OVL1 0x2BBF10; the kit's fire path calls it for a local SEAL's
    /// shot that is not `m_shot`, online): the counter steps and wraps past 200 to 0, and the shot's velocity y is kept
    /// in `m_228` (`m_fire_y`) -- the vertical aim UpdateLocalSeal sends next, in place of the aim goal.
    pub fn fire(&mut self, vel_y: Option<f32>) {
        self.fire_count = self.fire_count.wrapping_add(1);
        if self.fire_count > 200 {
            self.fire_count = 0;
        }
        if let Some(y) = vel_y {
            self.m_228 = y;
        }
    }

    /// (lane n20) `ReCreate` (seal_create.cpp: placement new over the body at a round's start, major state 5) zeroes
    /// the shots counter, and the body's health set-up (seal.cpp:1030-1048) puts the health back to the parameters'
    /// (full: the records' first `Hp` lines have `m_ffc == m_1014`), the last killer to 255 and the death's kind to -1.
    pub fn recreate(&mut self) {
        self.fire_count = 0;
        self.health = self.health_max;
        self.last_killer = 255;
        self.death_kind = -1;
    }

    /// UpdateLocalSeal's stores of the [`COMPUTED`] fields into the object `obj` (0x90 bytes); `m_228` is cleared after
    /// (the caller's: the next update reads the aim goal again).
    pub fn write(&self, obj: &mut [u8]) {
        obj[0..4].copy_from_slice(&self.pos[0].to_le_bytes());
        obj[4..8].copy_from_slice(&self.pos[1].to_le_bytes());
        obj[8..12].copy_from_slice(&self.pos[2].to_le_bytes());
        obj[0x64..0x66].copy_from_slice(&self.heading().to_le_bytes());
        // c0 = m_8 (throttle 0), c1 = m_10 (throttle 2), c2 = m_c (throttle 1)
        obj[0x7a] = to_s8(127.0 * saturate(self.throttle[0], -1.0, 1.0));
        obj[0x7b] = to_s8(127.0 * saturate(self.throttle[2], -1.0, 1.0));
        obj[0x7c] = to_s8(127.0 * saturate(self.throttle[1], -1.0, 1.0));
        // GetWeaponState: m_weapon_state & ~0x10
        obj[0x7e] = self.weapon_state & !0x10;
        obj[0x7f] = self.desired_state as u8;
        obj[0x80] = self.desired_stance as u8;
        let v = if self.m_228 == 0.0 { self.aim_goal_y } else { self.m_228 };
        obj[0x7d] = to_s8(128.0 * v);
        obj[0x8b] = self.fire_count;
        // six values as fractions of their full ones, rounded up: m_82..m_87 take parts 0, 3, 5, 4, 2, 1
        for (k, part) in [0usize, 3, 5, 4, 2, 1].into_iter().enumerate() {
            let f = saturate(self.health[part] / self.health_max[part], 0.0, 1.0);
            obj[0x82 + k] = (255.0f32 * f).ceil() as i32 as u8;
        }
        obj[0x76..0x78].copy_from_slice(&(self.last_killer as u16).to_le_bytes());
        obj[0x89] = self.death_kind.clamp(0, 255) as u8;
        obj[0x66..0x68].copy_from_slice(&(self.cur_item as u16).to_le_bytes());
        obj[0x8a] = self.fire_mode;
    }
}

/// `func_002BD270`: the position's change -- more than 4 sent; any other change only while `ctl`, the two bytes at 0x7a
/// and 0x7c of `zNetGetObject(index)->m_data` (NetObjectData + 0x1c), are both zero.
///
/// What `m_data` points to is not settled here: read as the SealState image those bytes are the controls 0 and 2, yet
/// on every record a due position that changed by less than 4 under a non-zero control went out (lane n6's contact
/// record, host: 166 position sends, none held back -- 51 of them under 4 with throttle 0 at 1.0). The records'
/// answer is that both bytes read 0 there: [`Fields::compare_ctl`] is that measured value, not a derived one.
pub fn position_changed(new: f32, old: f32, ctl: [u8; 2]) -> bool {
    let d = (new as f64 - old as f64).abs();
    if d > 4.0 {
        return true;
    }
    d != 0.0 && ctl[0] as i8 as f32 == 0.0 && ctl[1] as i8 as f32 == 0.0
}

/// DME's per-field state for one object: when each field was last sent and what (`pnSent`, the shadow the change is
/// tested against).
#[derive(Clone, Debug, Default)]
pub struct Fields {
    pub sent: std::collections::BTreeMap<u8, (u32, Vec<u8>)>,
    /// the bytes func_002BD270 tests (see [`position_changed`]): 0, 0 as the records show them
    pub compare_ctl: [u8; 2],
}

impl Fields {
    /// A field sent: its time and bytes kept.
    pub fn note(&mut self, id: u8, t: u32, bytes: &[u8]) {
        self.sent.insert(id, (t, bytes.to_vec()));
    }

    /// `func_0061A488` over `fields` at the update's net time `t`: each one known (sent before) whose rate has passed
    /// (strictly more) and whose bytes changed -- the position's by [`position_changed`] -- is sent and noted.
    pub fn select(&mut self, t: u32, obj: &[u8], fields: &[Field]) -> Vec<(u8, Vec<u8>)> {
        let mut out = vec![];
        for f in fields {
            let Some((last, old)) = self.sent.get(&f.id) else { continue };
            let rate = net::send::SCHEDULES[0][f.id as usize].rate;
            if last.wrapping_add(rate) >= t {
                continue;
            }
            let new = &obj[f.offset..f.offset + f.size];
            let changed = if f.id <= 2 {
                let n = f32::from_le_bytes(new.try_into().unwrap());
                let o = f32::from_le_bytes(old[..4].try_into().unwrap());
                position_changed(n, o, self.compare_ctl)
            } else {
                new != &old[..]
            };
            if changed {
                out.push((f.id, new.to_vec()));
            }
        }
        for (id, b) in &out {
            self.note(*id, t, b);
        }
        out
    }
}
