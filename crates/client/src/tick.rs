//! The mission's tick-decided render inputs, computed (lane M7): what the port's record fed the
//! viewer's mission fields (`[ms] N`'s `a0`, ...) made here from the simulation's state.
//!
//! **The shade** (`zdb::CNode::m_socom2_a0`, NodeSetup's light scale): CZSealBody::PostCheckDIDown
//! (seal_env.cpp) on a frame its ground probe found a polygon -- `data_003DF1B8` on,
//! `data_003DF1C0` < 0 -- takes `AiMaps.GetInterpolatedShadow(m_mapLoc, &m_posW,
//! data_0066B470)`, saturates it to [0, 1] and leaves `(int)(127 * (1 - light))` on the node;
//! [`interpolated_shadow`] is CAiMap::GetInterpolatedShadow (ai_maps.cpp) over `sim::aimap`.

use sim::aimap::{Loc, Map};

/// CAiCell's `m_shadow` (bits 22-23) and `m_inside` (bit 24).
fn cell_shadow(cell: u32, inside: bool) -> f32 {
    if inside && cell >> 24 & 1 != 0 {
        3.0
    } else {
        (cell >> 22 & 3) as f32
    }
}

/// `CAiMap::IsMapCell`: the row in the map and the column on its run.
fn is_map_cell(m: &Map, l: Loc) -> bool {
    m.on_run(l)
}

/// CAiMap::GetInterpolatedShadow: the cell's three neighbours toward the point (GetInterpolationCells:
/// the point's fraction of the cell, `m_idx`/`m_idy` times its offset from the cell's corner; past
/// half the neighbour after, else before), each tap's shadow weighed by the point's place between the
/// centres, renormalised when a tap is off the map (weight < 0.98), a third of it; 0 off the map's
/// rows/columns (IsCell). f32 throughout, in the decomp's order.
pub fn interpolated_shadow(m: &Map, loc: Loc, pos: [f32; 3], inside: bool) -> f32 {
    if !(loc.y < m.ny && loc.x < m.nx) {
        return 0.0;
    }
    let z = m.min[2] + loc.y as f32 * m.dy;
    let fx = m.idx * (pos[0] - (m.min[0] + loc.x as f32 * m.dx));
    let fy = m.idy * (pos[2] - z);
    let split = |f: f32| if f > 0.5 { (1i32, 1.5f32 - f) } else { (-1i32, 0.5f32 + f) };
    let ((dx, tx), (dy, ty)) = (split(fx), split(fy));
    let mut w = 0.0f32;
    let mut s = w;
    // the cell itself: GetCell(loc, 0) unguarded (the SEAL's own cell is on the map)
    let v = m.cell(loc).map_or(0.0, |c| cell_shadow(c, inside));
    let k = tx * ty;
    w += k;
    s += v * k;
    let at = |x: i32, y: i32| Loc {
        map: loc.map,
        x: (x as u32) & 0x1fff,
        y: (y as u32) & 0x1fff,
    };
    let taps = [
        (at(loc.x as i32 + dx, loc.y as i32), (1.0 - tx) * ty),
        (at(loc.x as i32, loc.y as i32 + dy), tx * (1.0 - ty)),
        (at(loc.x as i32 + dx, loc.y as i32 + dy), (1.0 - tx) * (1.0 - ty)),
    ];
    for (l, k) in taps {
        if is_map_cell(m, l)
            && let Some(c) = m.cell(l)
        {
            w += k;
            s += cell_shadow(c, inside) * k;
        }
    }
    if w < 0.98 {
        s /= w;
    }
    s * 0.33333334
}

/// The shade PostCheckDIDown leaves at a SEAL's place: its cell by `Map::location` (the SEAL's
/// m_mapLoc, kept by its tick as the cell under m_posW), `inside` data_0066B470. None off the map
/// (an invalid m_mapLoc: CAiMaps answers 1, the shade 0).
pub fn seal_shade(m: &Map, pos: [f32; 3], inside: bool) -> Option<i8> {
    let loc = m.location(pos)?;
    let light = interpolated_shadow(m, loc, pos, inside).clamp(0.0, 1.0);
    Some((127.0f32 * (1.0 - light)) as i32 as i8)
}

/// **The water ripples** (vis_ripple.cpp, CWaterRippleManager / CWaterRipple): the MZANIM's
/// RIPPLE_NODE_GROUP and RIPPLE records (zanim_cmd_tick.cpp's func_00263E20 / func_00263F90)
/// made into ripples over the world's surfaces; each frame CCoreState::Tick runs
/// `theWaterRippleManager.Tick(dT)` (while the mission runs and the HUD does not pause it) after
/// zVid_Swap and before RenderWorld, and each surface a live ripple reaches has its strip vertices'
/// heights and normals rewritten in place.
#[derive(Clone, Debug, Default)]
pub struct Ripple {
    /// the group's surfaces (by name, in RIPPLE_NODE_GROUP's order), or the one node
    pub nodes: Vec<Vec<u8>>,
    pub name: Option<Vec<u8>>,
    pub pos: [f32; 3],
    pub local: [f32; 3],
    pub limited: bool,
    pub growing: bool,
    pub directional: bool,
    pub timed: bool,
    pub swelling: bool,
    pub level: bool,
    pub rising: bool,
    pub visible: bool,
    pub dir: [f32; 3],
    pub speed: f32,
    pub phase: f32,
    pub radius: f32,
    pub radius_max: f32,
    pub radius_rate: f32,
    pub amp: f32,
    pub amp_max: f32,
    pub amp_rate: f32,
    pub rest_y: f32,
    pub height: f32,
    pub height_max: f32,
    pub height_rate: f32,
    pub freq: f32,
    pub time: f32,
    box_: [f32; 6],
}

fn norm3(v: &mut [f32; 3]) -> f32 {
    // CPnt3D::Normalize: sqrtf of the sum in order, then each times 1/len
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        v[0] *= inv;
        v[1] *= inv;
        v[2] *= inv;
    }
    len
}

impl Ripple {
    /// CWaterRipple::Tick: whether it is done.
    fn tick(&mut self, dt: f32) -> bool {
        let mut done = false;
        if self.timed {
            self.time -= dt;
            if self.time <= 0.0 {
                done = true;
            }
            if !done {
                if self.swelling {
                    self.amp += self.amp_rate * dt;
                    if self.amp >= self.amp_max {
                        self.swelling = false;
                        self.amp = self.amp_max;
                        self.amp_rate = self.amp / self.time;
                    }
                } else {
                    self.amp -= self.amp_rate * dt;
                    if self.amp < 0.0 {
                        self.amp = 0.0;
                    }
                }
                if self.level {
                    if self.rising {
                        self.height += self.height_rate * dt;
                        if self.height >= self.height_max {
                            self.rising = false;
                            self.height = self.height_max;
                            self.height_rate = self.height / self.time;
                        }
                    } else {
                        self.height -= self.height_rate * dt;
                        if self.height < 0.0 {
                            self.height = 0.0;
                        }
                    }
                }
            }
        }
        if !done {
            if self.growing && self.radius < self.radius_max {
                self.radius += self.radius_rate * dt;
                if self.radius > self.radius_max {
                    self.radius = self.radius_max;
                }
            }
            if self.timed || self.visible {
                self.phase -= self.speed * dt;
            }
        }
        done
    }

    /// CWaterRipple::GetOffset.
    fn offset(&self, p: &[f32; 3]) -> Option<[f32; 3]> {
        let mut d = [p[0] - self.local[0], p[1] - self.local[1], p[2] - self.local[2]];
        let mut dist = if self.directional {
            let x = (self.dir[0] * d[0] + self.dir[2] * d[2]).abs();
            norm3(&mut d);
            x
        } else {
            norm3(&mut d)
        };
        let k = if self.limited {
            if dist < self.radius {
                1.0 - dist / self.radius
            } else {
                return None;
            }
        } else {
            1.0
        };
        dist *= self.freq;
        dist += self.phase;
        let c = k * dist.cos();
        let a = c * self.amp;
        Some([a * d[0], if self.level { c * self.height } else { 0.0 }, a * d[2]])
    }
}

/// The ripples and the surfaces' places, as the frame needs them.
#[derive(Clone, Debug, Default)]
pub struct Ripples {
    pub list: Vec<Ripple>,
}

/// A surface the ripples reach: its name, its world matrix (BuildMTW), its box (GetBBox) and its
/// visuals' strips (`gamez::texfx::mesh_strips`, view 0).
pub struct Surface<'a> {
    pub name: &'a [u8],
    pub mtw: [f32; 16],
    pub bbox: [f32; 6],
    pub strips: Vec<(usize, Vec<(usize, usize, usize)>)>,
}

fn vpos(d: &[u8], origin: usize, v: usize) -> [f32; 3] {
    let f = |k: usize| f32::from_le_bytes(d[origin + 4 * k..origin + 4 * k + 4].try_into().unwrap());
    let s = |k: usize| i16::from_le_bytes([d[v + 2 * k], d[v + 2 * k + 1]]) as f32;
    [f(0) + s(0) / 16.0, f(1) + s(1) / 16.0, f(2) + s(2) / 16.0]
}

fn set_short(d: &mut [u8], at: usize, x: f32) {
    // (short) of a float: C's truncation, kept to 16 bits as the store does
    d[at..at + 2].copy_from_slice(&(x as i32 as i16).to_le_bytes());
}

impl Ripples {
    /// The MZANIM's ripples (func_00263E20's groups, then func_00263F90 for each RIPPLE record, in
    /// the sets' order): only records naming a group (flag 1) and no follow node are made here.
    pub fn from_zanim(sets: &[ui::zanim::Set]) -> (Ripples, Vec<String>) {
        let mut groups: Vec<(Vec<u8>, Vec<Vec<u8>>)> = vec![];
        let mut refused = vec![];
        for s in sets {
            for a in &s.anims {
                for q in &a.seqs {
                    for c in q.cmds.iter().filter(|c| c.ty == 0x26 && c.data.len() >= 8) {
                        let g = s.name(a, c.data[4] as usize).unwrap_or_default().to_vec();
                        let n = c.data[5] as usize;
                        let members: Vec<Vec<u8>> = (0..n)
                            .filter_map(|i| c.data.get(8 + 4 * i..12 + 4 * i))
                            .map(|w| {
                                s.name(a, u32::from_le_bytes(w.try_into().unwrap()) as usize)
                                    .unwrap_or_default()
                                    .to_vec()
                            })
                            .collect();
                        if members.iter().any(|m| m.contains(&b'*')) {
                            refused.push(format!("group {}: a wildcard", String::from_utf8_lossy(&g)));
                        }
                        match groups.iter_mut().find(|x| x.0 == g) {
                            Some(x) => {
                                for m in members {
                                    if !x.1.contains(&m) {
                                        x.1.push(m);
                                    }
                                }
                            }
                            None => groups.push((g, members)),
                        }
                    }
                }
            }
        }
        let mut out = Ripples::default();
        for s in sets {
            for a in &s.anims {
                for q in &a.seqs {
                    for c in q.cmds.iter().filter(|c| c.ty == 0x25 && c.data.len() >= 0x40) {
                        let d = &c.data;
                        let f = |o: usize| f32::from_le_bytes(d[o..o + 4].try_into().unwrap());
                        let flags = u16::from_le_bytes([d[4], d[5]]);
                        let (name, group, node, at) = (d[6], d[7], d[8], d[9]);
                        if flags & 1 == 0 || node != 0 || at != 0 || flags & 0x80 != 0 {
                            refused.push(format!("a RIPPLE record of flags {flags:#x}, node {node}, at {at}"));
                            continue;
                        }
                        let gname = s.name(a, group as usize).unwrap_or_default();
                        let Some(g) = groups.iter().find(|x| x.0 == gname) else {
                            refused.push(format!("RIPPLE: no group {}", String::from_utf8_lossy(gname)));
                            continue;
                        };
                        let mut r = Ripple {
                            nodes: g.1.clone(),
                            name: (name > 0).then(|| s.name(a, name as usize).unwrap_or_default().to_vec()),
                            pos: [f(0xc), f(0x10), f(0x14)],
                            speed: f(0x24),
                            amp: f(0x28),
                            amp_max: f(0x28),
                            freq: f(0x2c),
                            ..Default::default()
                        };
                        let period = f(0x34);
                        if period > 0.0 {
                            r.timed = true;
                            r.time = period;
                            r.swelling = true;
                            r.amp_rate = r.amp_max / 0.25;
                            r.amp = 0.0;
                        }
                        if flags & 8 != 0 {
                            r.directional = true;
                            r.dir = [f(0x18), f(0x1c), f(0x20)];
                        }
                        if flags & 0x40 != 0 {
                            // SetLevel: the rest height read at the first frame (`rest_from`)
                            r.level = true;
                            r.height = f(0x30);
                            r.height_max = f(0x30);
                            r.rest_y = f32::NAN;
                            if r.timed {
                                r.rising = true;
                                r.height_rate = r.height_max / 0.25;
                                r.height = 0.0;
                            }
                        }
                        if flags & 0x10 != 0 {
                            r.limited = true;
                            r.radius_max = f(0x38);
                            if flags & 0x20 != 0 {
                                r.growing = true;
                                r.radius = 0.0;
                                r.radius_rate = r.radius_max / f(0x3c);
                            } else {
                                r.radius = r.radius_max;
                            }
                        }
                        if flags & 2 != 0 {
                            r.timed = true;
                            r.time = period;
                            if r.level && !r.rising {
                                r.height_rate = r.height / r.time;
                            }
                        }
                        out.list.push(r);
                    }
                }
            }
        }
        (out, refused)
    }

    /// SetLevel's rest height: the first strip vertex's y of the group's first surface's first
    /// visual (as the surfaces stand when the ripple is made).
    pub fn set_rest(&mut self, mdls: &[gamez::vis::Mdl], first: &dyn Fn(&[u8]) -> Option<(usize, usize, usize)>) {
        for r in self.list.iter_mut().filter(|r| r.level && r.rest_y.is_nan()) {
            r.rest_y = 0.0;
            if let Some((zi, origin, v)) = r.nodes.first().and_then(|n| first(n)) {
                r.rest_y = vpos(&mdls[zi].data, origin, v)[1];
            }
        }
    }

    /// CWaterRippleManager::Tick(dt): `rendered` answers CNode::Rendered(2) by name (drawn in the
    /// last frame's RenderWorld). Returns the surfaces to ripple, in AddNode's order.
    pub fn update(&mut self, dt: f32, rendered: &dyn Fn(&[u8]) -> bool) -> Vec<Vec<u8>> {
        let mut nodes: Vec<Vec<u8>> = vec![];
        let mut i = 0;
        while i < self.list.len() {
            let r = &mut self.list[i];
            r.visible = r.nodes.iter().any(|n| rendered(n));
            if r.visible {
                for n in &r.nodes {
                    if !nodes.contains(n) {
                        nodes.push(n.clone());
                    }
                }
            }
            if r.tick(dt) {
                self.list.remove(i);
            } else {
                i += 1;
            }
        }
        if self.list.is_empty() { vec![] } else { nodes }
    }

    /// CWaterRippleManager::Ripple(node): Gather (the surface's inverse world matrix, each live
    /// ripple that reaches it placed in its frame), then every strip vertex of its visuals.
    pub fn ripple(&mut self, s: &Surface, mdls: &mut [gamez::vis::Mdl]) {
        let inv = pkt::vu0::inverse_uniform_scale(&s.mtw);
        let mut active = vec![];
        for (k, r) in self.list.iter_mut().enumerate() {
            if !(r.timed || r.visible) {
                continue;
            }
            let member = r.nodes.iter().any(|n| n.as_slice() == s.name);
            let hit = if r.limited {
                r.local = pkt::vu0::transform3(&inv, &r.pos);
                member && {
                    r.box_ = [
                        r.local[0] - r.radius,
                        r.local[1],
                        r.local[2] - r.radius,
                        r.local[0] + r.radius,
                        r.local[1],
                        r.local[2] + r.radius,
                    ];
                    let (b, m) = (&s.bbox, &r.box_);
                    (b[3] >= m[0] && b[0] <= m[3]) && (b[5] >= m[2] && b[2] <= m[5])
                }
            } else {
                if member {
                    r.local = pkt::vu0::transform3(&inv, &r.pos);
                }
                member
            };
            if hit {
                active.push(k);
            }
        }
        if active.is_empty() {
            return;
        }
        for (zi, strips) in &s.strips {
            let d = &mut mdls[*zi].data;
            for &(origin, verts, nv) in strips {
                for i in 0..nv {
                    let v = verts + 16 * i;
                    let mut p = vpos(d, origin, v);
                    let mut off = [0.0f32; 3];
                    let (mut any, mut level, mut y) = (false, false, 0.0f32);
                    for &k in &active {
                        let r = &self.list[k];
                        if let Some(o) = r.offset(&p) {
                            any = true;
                            off = [off[0] + o[0], off[1] + o[1], off[2] + o[2]];
                            if r.level {
                                level = true;
                                y = r.rest_y;
                            }
                        }
                    }
                    if !any {
                        continue;
                    }
                    if level {
                        off[1] += y;
                    }
                    let mut n = [off[0], 1.0, off[2]];
                    norm3(&mut n);
                    set_short(d, v + 6, 32767.5 * n[0]);
                    set_short(d, v + 12, 32767.5 * n[1]);
                    set_short(d, v + 14, 32767.5 * n[2]);
                    if level {
                        p[1] = off[1];
                        let f = |k: usize| f32::from_le_bytes(d[origin + 4 * k..origin + 4 * k + 4].try_into().unwrap());
                        let o = [f(0), f(1), f(2)];
                        for k in 0..3 {
                            set_short(d, v + 2 * k, 16.0 * (p[k] - o[k]));
                        }
                    }
                }
            }
        }
    }
}

/// **The rand stream** (the port's newlib LCG, platform/newlib.c): `next = next * 6364136223846793005
/// + 1`, a draw the top word's low 31 bits. zSysInit (zsys_init.cpp) seeds it from the CD clock's BCD
/// bytes, `srand(year + month + day + hour * 100 + minute * 10000 + second)`, then `srand(rand())`.
pub const LCG_A: u64 = 6364136223846793005;

/// The state after zSysInit's two seeds, the clock's BCD bytes (year, month, day, hour, minute,
/// second) as sceCdReadClock leaves them; one draw made (the second seed's).
pub fn rand_seeded(bcd: [u8; 6]) -> u64 {
    let [y, mo, d, h, mi, s] = bcd.map(|b| b as u32);
    let seed = y
        .wrapping_add(mo)
        .wrapping_add(d)
        .wrapping_add(h * 100)
        .wrapping_add(mi * 10000)
        .wrapping_add(s);
    let next = (seed as u64).wrapping_mul(LCG_A).wrapping_add(1);
    ((next >> 32) & 0x7fff_ffff) as u64
}

/// The BCD clock of a Unix time (UTC: PLAT_CLOCK's gmtime), as sceCdReadClock gives it.
pub fn bcd_clock(t: i64) -> [u8; 6] {
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    // civil from days (Howard Hinnant's)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    let bcd = |v: i64| ((v / 10) << 4 | v % 10) as u8;
    [bcd(y % 100), bcd(m), bcd(d), bcd(secs / 3600), bcd(secs / 60 % 60), bcd(secs % 60)]
}

/// The state `n` draws on (the LCG's jump by squaring).
pub fn lcg_jump(mut state: u64, mut n: u64) -> u64 {
    let (mut a, mut c) = (LCG_A, 1u64);
    while n > 0 {
        if n & 1 != 0 {
            state = state.wrapping_mul(a).wrapping_add(c);
        }
        c = c.wrapping_mul(a.wrapping_add(1));
        a = a.wrapping_mul(a);
        n >>= 1;
    }
    state
}

/// CPipe::RandomizeOverlay from a state: each pixel `(int)(255 * (4.656613e-10f * rand()))`; the
/// state after.
pub fn overlay_noise(mut state: u64, n: usize) -> (Vec<u8>, u64) {
    let mut px = Vec::with_capacity(n);
    for _ in 0..n {
        state = state.wrapping_mul(LCG_A).wrapping_add(1);
        let r = ((state >> 32) & 0x7fff_ffff) as i32;
        let f = 4.656613e-10f32 * r as f32;
        px.push((255.0f32 * f) as i32 as u8);
    }
    (px, state)
}
