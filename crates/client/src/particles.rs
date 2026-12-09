//! The particle system (lane M10): the decomp's `zparticle/` -- `Particle::Source` (an emitter:
//! zparticle_source.cpp's Tick, the defaults func_0032AB20, SetActive), `Particle::Instance` (one
//! live particle: zparticle_instance.cpp's constructor, Tick, Render, the live list and the pool),
//! `Particle::Props` (zparticle_props.cpp: the shared properties, copied on write, their scale /
//! colour / texture sequences and the distance fade) and `Particle::Tick` (zparticle.cpp: the
//! instances ticked, then every source in `Source::list`'s order) -- with ZAnim's PARTICLE_SOURCE
//! (`zAnimParticleSourceTick`, zanim_cmd_tick.cpp) onto a source.
//!
//! A source is kept as the game's 0x138 bytes (78 words, `Source::w`) with a mask of the bits this
//! side knows (`known`): what the heap left in a new source (`new` of func_0032B120 does not clear
//! it) stays unknown until something writes it, and the pointers (the node, the texture vector, the
//! properties, the collision node) are kept beside the words and never compared. The rand stream is
//! the port's newlib LCG (`tick::LCG_A`): every Range::Get, a texture's pick and a rotated
//! instance's two draws advance it, in the decomp's order.
//!
//! What the host must supply: each source node's world matrix (`BuildMTW`), the camera's position
//! (`Source::referencePositionW` and Render's distance), the world's wind (`m_Wind`, only for
//! properties with friction), `Instance::ageFactor` (SetDynamicLOD's, by the lodLevel valve), the
//! camera's TestFOV (only for a source whose `m_fovFlag` is not ALL_IN), and the rand state.

use std::collections::VecDeque;

/// The negative control asked for (`MZ_NC`): `tail` (a new instance appended to the live list, not
/// pushed at its head), `exp` (the friction by the true exponential, not FastExp), `order` (the
/// position's perturbation drawn before the velocity's), `age1` (ageFactor held at 1), `dist` (a
/// distance-interval source's phase carried on by time).
pub fn nc(name: &str) -> bool {
    std::env::var("MZ_NC").is_ok_and(|v| v.split(',').any(|x| x == name))
}

/// A source's words (0x138 bytes).
pub const WORDS: usize = 78;

/// Byte offsets of `Particle::Source` (zparticle.h).
pub mod off {
    pub const ACTIVE: usize = 0x0;
    pub const GOOD_POS: usize = 0x1;
    pub const FROZEN: usize = 0x2;
    pub const OUT_OF_RANGE: usize = 0x3;
    pub const OLD_POS: usize = 0x4;
    pub const TINT: usize = 0x10;
    pub const B14: usize = 0x14;
    pub const FREEZABLE: usize = 0x17;
    pub const LANDMARK: usize = 0x18;
    pub const DO_AGE_LOD: usize = 0x19;
    pub const DO_SPAWN_LOD: usize = 0x1A;
    pub const DIST_INTERVAL: usize = 0x1B;
    pub const PERIOD: usize = 0x1C;
    pub const INV_PERIOD: usize = 0x20;
    pub const STREAK_LEN: usize = 0x24;
    pub const STREAK_FADE: usize = 0x28;
    pub const MIN_ROT: usize = 0x2C;
    pub const DRAW_TYPE: usize = 0x3C;
    pub const NUM_PERIODS: usize = 0x40;
    pub const PHASE: usize = 0x44;
    pub const NUMBER: usize = 0x48;
    pub const DISTANCE: usize = 0x4C;
    pub const NODE: usize = 0x50;
    pub const OFFSET: usize = 0x54;
    pub const PERTURB_POS: usize = 0x60;
    pub const ROTATION: usize = 0x78;
    pub const LOCAL_VEL: usize = 0x90;
    pub const WORLD_VEL: usize = 0x9C;
    pub const INHERIT_VEL: usize = 0xA8;
    pub const PER_PARTICLE_VEL: usize = 0xA9;
    pub const PERTURB_VEL: usize = 0xAC;
    pub const RADIUS: usize = 0xC4;
    pub const LIFESPAN: usize = 0xCC;
    pub const INITIAL_AGE: usize = 0xD4;
    pub const TEXTURES: usize = 0xDC;
    pub const PROPS: usize = 0xE8;
    pub const BBOX_MIN: usize = 0xEC;
    pub const BBOX_MAX: usize = 0xF8;
    pub const DI_NODE: usize = 0x104;
    pub const HAS_BBOX: usize = 0x120;
    pub const FILLED_VOLUME: usize = 0x124;
    pub const PARTICLE_EX: usize = 0x128;
    pub const SHUTTING_OFF: usize = 0x12C;
    pub const FOV_FLAG: usize = 0x12D;
    pub const REFCOUNT: usize = 0x130;
    pub const W134: usize = 0x134;
}

/// The bits of each word that are the game's values (not pointers, not padding): what is compared.
pub fn compare_mask(k: usize) -> u32 {
    match k * 4 {
        off::NODE | off::PROPS | off::DI_NODE | off::PARTICLE_EX => 0,
        o if (off::TEXTURES..off::TEXTURES + 12).contains(&o) => 0,
        o if (off::DI_NODE + 4..off::HAS_BBOX).contains(&o) => 0,
        off::DRAW_TYPE => 0xFF,
        off::INHERIT_VEL => 0xFFFF,
        off::HAS_BBOX => 0xFF,
        off::SHUTTING_OFF => 0xFFFF,
        _ => 0xFFFF_FFFF,
    }
}

/// The game's rand(): the port's newlib LCG, a draw the state's top word's low 31 bits.
#[derive(Clone, Copy, Debug)]
pub struct Rand {
    pub state: u64,
    pub draws: u64,
}

pub static DT_FRAME: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub fn dt_trace(v: i32) {
    use std::sync::OnceLock;
    static W: OnceLock<(i64, i64)> = OnceLock::new();
    let w = *W.get_or_init(|| {
        let v = std::env::var("N50DT").unwrap_or_default();
        let (a, b) = v.split_once('-').unwrap_or((&v, &v));
        (a.parse().unwrap_or(-1), b.parse().unwrap_or(-1))
    });
    let f = DT_FRAME.load(std::sync::atomic::Ordering::Relaxed);
    if w.0 < 0 || f < w.0 || f > w.1 {
        return;
    }
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let mut names = vec![];
    for l in bt.lines() {
        let l = l.trim();
        if let Some(i) = l.find(": ") {
            let n = &l[i + 2..];
            if n.contains("backtrace") || n.contains("dt_trace") || n.contains("Rand>::next") {
                continue;
            }
            let n = n.rsplit_once("::h").map_or(n, |x| x.0);
            names.push(n.to_string());
            if names.len() >= 14 {
                break;
            }
        }
    }
    eprintln!("[n50dt] {f} {v}  {}", names.join(" < "));
}

impl Rand {
    pub fn next(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(crate::tick::LCG_A).wrapping_add(1);
        self.draws += 1;
        let v = ((self.state >> 32) & 0x7FFF_FFFF) as i32;
        dt_trace(v);
        v
    }
}

/// A texture as the particles hold it: its name (`CWorld::GetTexHandle`'s; the viewer finds the
/// world's texture by it).
pub type Tex = Vec<u8>;

/// `Particle::Props` (0x68 bytes): the properties sources share, counted, copied on write.
#[derive(Clone, Debug)]
pub struct Props {
    pub refc: i32,
    pub tex_seq: Vec<(f32, Tex)>,
    pub color_seq: Vec<(f32, [f32; 4])>,
    pub scale_seq: Vec<(f32, f32)>,
    pub model: Option<Vec<u8>>,
    pub friction: f32,
    pub accel: [f32; 4],
    pub wind_factor: f32,
    pub priority: f32,
    pub near1: f32,
    pub near2: f32,
    pub far1: f32,
    pub far2: f32,
    pub inv_near: f32,
    pub inv_far: f32,
    pub density: f32,
    pub check_fade: bool,
}

impl Default for Props {
    /// `Props::Create`: SOCOM 1's defaults -- one reference, no fade (the far fade at FLT_MAX),
    /// wind at full.
    fn default() -> Props {
        Props {
            refc: 1,
            tex_seq: vec![],
            color_seq: vec![],
            scale_seq: vec![],
            model: None,
            friction: 0.0,
            accel: [0.0; 4],
            wind_factor: 1.0,
            priority: 0.0,
            near1: 0.0,
            near2: 0.0,
            far1: f32::MAX,
            far2: f32::MAX,
            inv_near: 0.0,
            inv_far: 0.0,
            density: 0.0,
            check_fade: false,
        }
    }
}

impl Props {
    /// `GetOpacity(dist)`.
    pub fn opacity(&self, dist: f32) -> f32 {
        if dist >= self.far2 || dist <= self.near1 {
            0.0
        } else if dist > self.far1 {
            self.inv_far * (self.far2 - dist)
        } else if dist < self.near2 {
            self.inv_near * (dist - self.near1)
        } else {
            1.0
        }
    }

    /// The key in force at `age` (the last before the first after it), clamped; `None` for none.
    fn key<T>(seq: &[(f32, T)], age: f32) -> Option<i32> {
        let n = seq.len() as i32;
        if n == 0 {
            return None;
        }
        let k = seq.iter().position(|e| age < e.0).map_or(n - 1, |i| i as i32 - 1);
        Some(k)
    }

    /// `GetScale(age)`.
    pub fn scale(&self, age: f32) -> f32 {
        let Some(k) = Self::key(&self.scale_seq, age) else { return 1.0 };
        let n = self.scale_seq.len() as i32;
        if k < 0 {
            return self.scale_seq[0].1;
        }
        if k >= n - 1 {
            return self.scale_seq[(n - 1) as usize].1;
        }
        let (a, b) = (self.scale_seq[k as usize], self.scale_seq[k as usize + 1]);
        let t = (age - a.0) / (b.0 - a.0);
        a.1 + t * (b.1 - a.1)
    }

    /// `GetColor(age)`: interpolated by `sceVu0InterVector(c1, c0, t)` (the port's vu0.c: each lane
    /// c1 * t + c0 * (1 - t)); no keys: white fading over the first unit of age.
    pub fn color(&self, age: f32) -> [f32; 4] {
        let n = self.color_seq.len() as i32;
        if n == 0 {
            let w = if age <= 0.0 {
                1.0
            } else if age >= 1.0 {
                0.0
            } else {
                1.0 - age
            };
            return [1.0, 1.0, 1.0, w];
        }
        let k = Self::key(&self.color_seq, age).unwrap();
        if k < 0 {
            return self.color_seq[0].1;
        }
        if k >= n - 1 {
            return self.color_seq[(n - 1) as usize].1;
        }
        let (a, b) = (self.color_seq[k as usize], self.color_seq[k as usize + 1]);
        let t = (age - a.0) / (b.0 - a.0);
        let s = 1.0 - t;
        std::array::from_fn(|i| {
            let acc = b.1[i] * t;
            acc + a.1[i] * s
        })
    }

    /// `GetTexture(age)`.
    pub fn texture(&self, age: f32) -> Option<&Tex> {
        let k = Self::key(&self.tex_seq, age)?;
        let n = self.tex_seq.len() as i32;
        let k = k.clamp(0, n - 1);
        Some(&self.tex_seq[k as usize].1)
    }

    /// `SetNearFade(a, b)` (the squares given).
    pub fn set_near_fade(&mut self, a: f32, b: f32) {
        self.near1 = a;
        self.near2 = b;
        self.inv_near = if a == b { 0.0 } else { 1.0 / (self.near2 - self.near1) };
        self.check_fade = true;
    }

    /// `SetFarFade(a, b)`.
    pub fn set_far_fade(&mut self, a: f32, b: f32) {
        self.far1 = a;
        self.far2 = b;
        self.inv_far = if a == b { 0.0 } else { 1.0 / (self.far2 - self.far1) };
        self.check_fade = true;
    }
}

/// `Particle::Source`: its words, the bits known, and what its pointers point at.
#[derive(Clone, Debug)]
pub struct Source {
    pub w: [u32; WORDS],
    pub known: [u32; WORDS],
    /// `m_props` (an index of [`System::props`]).
    pub props: usize,
    /// `m_textures` (the texture list a particle picks from at random).
    pub textures: Vec<Tex>,
    /// `m_node` (the host's node id).
    pub node: Option<usize>,
    /// `m_model` of the properties is a name; a model is never drawn here (no source has one).
    pub deleted: bool,
}

impl Source {
    pub fn byte(&self, o: usize) -> u8 {
        (self.w[o / 4] >> ((o % 4) * 8)) as u8
    }
    pub fn set_byte(&mut self, o: usize, v: u8) {
        let k = o / 4;
        let sh = (o % 4) * 8;
        self.w[k] = self.w[k] & !(0xFF << sh) | (v as u32) << sh;
        self.known[k] |= 0xFF << sh;
    }
    pub fn f(&self, o: usize) -> f32 {
        f32::from_bits(self.w[o / 4])
    }
    pub fn set_f(&mut self, o: usize, v: f32) {
        self.w[o / 4] = v.to_bits();
        self.known[o / 4] = !0;
    }
    pub fn i(&self, o: usize) -> i32 {
        self.w[o / 4] as i32
    }
    pub fn set_i(&mut self, o: usize, v: i32) {
        self.w[o / 4] = v as u32;
        self.known[o / 4] = !0;
    }
    pub fn p3(&self, o: usize) -> [f32; 3] {
        [self.f(o), self.f(o + 4), self.f(o + 8)]
    }
    pub fn set_p3(&mut self, o: usize, p: [f32; 3]) {
        for k in 0..3 {
            self.set_f(o + 4 * k, p[k]);
        }
    }
    /// Whether every bit of the words at [o, o + 4n) is known.
    pub fn known_at(&self, o: usize, n: usize) -> bool {
        (0..n).all(|k| self.known[o / 4 + k] == !0)
    }
    fn unknown_at(&mut self, o: usize, n: usize) {
        for k in 0..n {
            self.known[o / 4 + k] = 0;
        }
    }

    /// `Range::Get` over the range at `o` (`m_min + (m_max - m_min) * (4.656613e-10f * rand())`).
    fn range(&self, o: usize, r: &mut Rand) -> f32 {
        let (lo, hi) = (self.f(o), self.f(o + 4));
        let x = r.next() as f32;
        lo + (hi - lo) * (4.656613e-10f32 * x)
    }

    /// The words that differ from a record's (known bits only, pointers and padding masked): the
    /// byte offsets.
    pub fn differs(&self, rec: &[u32]) -> Vec<usize> {
        (0..WORDS)
            .filter(|&k| {
                let m = compare_mask(k) & self.known[k];
                rec.get(k).is_some_and(|&r| self.w[k] & m != r & m)
            })
            .map(|k| k * 4)
            .collect()
    }

    /// The words this side knows whole (of the compared ones).
    pub fn known_words(&self) -> usize {
        (0..WORDS).filter(|&k| compare_mask(k) != 0 && self.known[k] & compare_mask(k) == compare_mask(k)).count()
    }
}

/// `Particle::Instance` (0x54 bytes).
#[derive(Clone, Debug)]
pub struct Inst {
    pub source: Option<usize>,
    pub tex: Option<Tex>,
    pub age: f32,
    /// `m_10`: a streak's start (its position), a rotated one's angle, spin and spin rate -- never
    /// written by the constructor for a billboard or an XZ, nor its first word for a rotated one:
    /// what the slot last held (`None` where the pool's first contents are not known).
    pub m10: [Option<u32>; 4],
    pub pos: [f32; 4],
    pub vel: [f32; 4],
    pub props: Option<usize>,
    pub m44: f32,
    pub life: f32,
    pub inv_life: f32,
    /// Whether its position and velocity are computed (false once pulled toward a wind this side
    /// does not know).
    pub known: bool,
}

impl Default for Inst {
    fn default() -> Inst {
        Inst {
            source: None,
            tex: None,
            age: 0.0,
            m10: [None; 4],
            pos: [0.0; 4],
            vel: [0.0; 4],
            props: None,
            m44: 0.0,
            life: 0.0,
            inv_life: 0.0,
            known: true,
        }
    }
}

/// One element of `Particle::buffer` as Instance::Render fills it.
#[derive(Clone, Debug, PartialEq)]
pub struct Elem {
    pub color: [f32; 4],
    pub scale: f32,
    pub tex: Option<Tex>,
    pub depth: f32,
    /// The instance's slot (its m_10 and m_pos: `System::insts`).
    pub inst: usize,
    pub source: usize,
}

/// A buffered particle as the draw reads it (BufferElement and what it reads of its instance and
/// source), captured at Particle::Render.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub draw_type: i32,
    pub tint: i32,
    pub tex: Option<Tex>,
    pub color: [f32; 4],
    pub scale: f32,
    pub depth: f32,
    /// The instance's m_10 (words this side does not know as 0: read only by a rotated or
    /// streaked draw, whose words are known) and m_pos.
    pub m10: [f32; 4],
    pub pos: [f32; 4],
    pub streak: [f32; 2],
}

impl System {
    /// The elements as the draw reads them.
    pub fn drawn(&self, el: &[Elem]) -> Vec<Drawn> {
        el.iter()
            .map(|e| {
                let it = &self.insts[e.inst];
                let src = &self.sources[e.source];
                Drawn {
                    draw_type: src.byte(off::DRAW_TYPE) as i32,
                    tint: src.i(off::TINT),
                    tex: e.tex.clone(),
                    color: e.color,
                    scale: e.scale,
                    depth: e.depth,
                    m10: it.m10.map(|w| f32::from_bits(w.unwrap_or(0))),
                    pos: it.pos,
                    streak: [src.f(off::STREAK_LEN), src.f(off::STREAK_FADE)],
                }
            })
            .collect()
    }
}

/// The world's wind (`CWind`, node_world.cpp): `m_Wind` and what its Tick keeps.
#[derive(Clone, Debug)]
pub struct Wind {
    pub wind: [f32; 4],
    pub az_goal: f32,
    pub zen_goal: f32,
    pub speed_goal: f32,
    pub az_delta: f32,
    pub zen_delta: f32,
    pub speed_delta: f32,
    pub az: f32,
    pub zen: f32,
    pub speed: f32,
    pub az_off: f32,
    pub az_off_min: f32,
    pub az_off_max: f32,
    pub zen_off: f32,
    pub zen_off_min: f32,
    pub zen_off_max: f32,
    pub az_off_vel: f32,
    pub zen_off_vel: f32,
    pub speed_off: f32,
    pub speed_off_min: f32,
    pub speed_off_max: f32,
    pub speed_off_vel: f32,
    pub tick_goal: bool,
    pub tick_az: bool,
    pub tick_zen: bool,
    pub tick_speed: bool,
}

impl Default for Wind {
    /// `CWind::Reset` (m_Wind as the constructor left it: not written until the first Tick).
    fn default() -> Wind {
        Wind {
            wind: [0.0; 4],
            az_goal: 0.0,
            zen_goal: 0.0,
            speed_goal: 8.0,
            az_delta: 0.0,
            zen_delta: 0.0,
            speed_delta: 0.0,
            az: 0.0,
            zen: 0.0,
            speed: 8.0,
            az_off: 0.0,
            az_off_min: -0.785_398_2,
            az_off_max: 0.785_398_2,
            zen_off: 0.0,
            zen_off_min: -0.785_398_2,
            zen_off_max: 0.785_398_2,
            az_off_vel: 0.261_799_4,
            zen_off_vel: 0.087_266_46,
            speed_off: 3.0,
            speed_off_min: -7.5,
            speed_off_max: 9.0,
            speed_off_vel: 3.0,
            tick_goal: false,
            tick_az: false,
            tick_zen: false,
            tick_speed: false,
        }
    }
}

impl Wind {
    /// The WIND command (`CWind::CmdTickWind`, node_world.cpp) on the world's wind: each goal
    /// reached at once or over its time, the gusts' ranges and rates.
    pub fn command(&mut self, rec: &[u8]) {
        let f = |o: usize| f32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        let flags = u16::from_le_bytes([rec[4], rec[5]]);
        if flags & 1 != 0 {
            let t = f(0xC);
            self.az_goal = f(0x8);
            if t > 0.01 {
                self.az_delta = (self.az_goal - self.az) / t;
                self.tick_goal = true;
                self.tick_az = true;
            } else {
                self.az = self.az_goal;
            }
        }
        if flags & 2 != 0 {
            let t = f(0x14);
            self.zen_goal = f(0x10);
            if t > 0.01 {
                self.zen_delta = (self.zen_goal - self.zen) / t;
                self.tick_goal = true;
                self.tick_zen = true;
            } else {
                self.zen = self.zen_goal;
            }
        }
        if flags & 4 != 0 {
            let t = f(0x1C);
            self.speed_goal = f(0x18);
            if t > 0.01 {
                self.speed_delta = (self.speed_goal - self.speed) / t;
                self.tick_goal = true;
                self.tick_speed = true;
            } else {
                self.speed = self.speed_goal;
            }
        }
        if flags & 8 != 0 {
            self.az_off_min = f(0x20);
            self.az_off_max = f(0x24);
        }
        if flags & 0x10 != 0 {
            self.az_off_vel = f(0x28);
        }
        if flags & 0x20 != 0 {
            self.zen_off_min = f(0x2C);
            self.zen_off_max = f(0x30);
        }
        if flags & 0x40 != 0 {
            self.zen_off_vel = f(0x34);
        }
        if flags & 0x80 != 0 {
            self.speed_off_min = f(0x38);
            self.speed_off_max = f(0x3C);
        }
        if flags & 0x100 != 0 {
            self.speed_off_vel = f(0x40);
        }
    }

    /// `CWind::TickGoal(dt)`.
    fn tick_goal(&mut self, dt: f32) {
        fn step(v: &mut f32, d: f32, goal: f32, on: &mut bool, dt: f32) {
            if !*on {
                return;
            }
            *v += d * dt;
            if d > 0.0 {
                if !(*v < goal) {
                    *v = goal;
                    *on = false;
                }
            } else if *v <= goal {
                *v = goal;
                *on = false;
            }
        }
        step(&mut self.az, self.az_delta, self.az_goal, &mut self.tick_az, dt);
        step(&mut self.zen, self.zen_delta, self.zen_goal, &mut self.tick_zen, dt);
        step(&mut self.speed, self.speed_delta, self.speed_goal, &mut self.tick_speed, dt);
        self.tick_goal = self.tick_az || self.tick_zen || self.tick_speed;
    }

    /// `CWind::Tick(dt)`: the goals, then the three offsets' draws, then the vector.
    pub fn tick(&mut self, dt: f32, r: &mut Rand) -> Result<(), String> {
        if self.tick_goal {
            self.tick_goal(dt);
        }
        fn offset(off: &mut f32, vel: f32, lo: f32, hi: f32, dt: f32, r: &mut Rand) {
            let x = 4.656613e-10f32 * r.next() as f32;
            *off += dt * (vel * (2.0 * x - 1.0));
            *off = if *off < hi { *off } else { hi };
            *off = if *off > lo { *off } else { lo };
        }
        offset(&mut self.az_off, self.az_off_vel, self.az_off_min, self.az_off_max, dt, r);
        offset(&mut self.zen_off, self.zen_off_vel, self.zen_off_min, self.zen_off_max, dt, r);
        offset(&mut self.speed_off, self.speed_off_vel, self.speed_off_min, self.speed_off_max, dt, r);
        let mut az = self.az + self.az_off;
        let mut zen = self.zen + self.zen_off;
        let mut speed = self.speed + self.speed_off;
        if speed < 0.0 {
            speed = -speed;
            az += 3.141_592_7;
        }
        zen = if zen < 90.0 { zen } else { 90.0 };
        zen = if zen > -90.0 { zen } else { -90.0 };
        if az < 0.0 {
            while az < 0.0 {
                az += 6.283_185_5;
            }
        } else if az >= 6.283_185_5 {
            while az >= 6.283_185_5 {
                az -= 6.283_185_5;
            }
        }
        let mut x = az.sin();
        let mut z = az.cos();
        x = -x;
        z = -z;
        let y = 0.011_111_111f32 * zen;
        let scale = if y >= 0.0 { 1.0 - y } else { 1.0 + y };
        x *= scale;
        z *= scale;
        let w = self.wind[3];
        self.wind = [x * speed, y * speed, z * speed, w * speed];
        Ok(())
    }
}

/// The 18 floats func_0032AB20 sets the ranges from (OVL1 .data 0x3DFEC8, every 8 bytes): the
/// perturbations of position and velocity, the radius, the life and the initial age, min and max.
pub fn range_defaults(ftscore: &overlay::Overlay) -> Option<[f32; 18]> {
    let mut d = [0.0f32; 18];
    for (k, v) in d.iter_mut().enumerate() {
        *v = f32::from_le_bytes(ftscore.at(0x3DFEC8 + 8 * k as u32, 4)?.try_into().ok()?);
    }
    Some(d)
}

/// `ageRateLimits` (OVL1 0x3E13E0): SetDynamicLOD's `Instance::ageFactor` per level, and
/// `lodLevelLimits` (0x3E13A0), the lodLevel valve's value per level.
pub fn age_rates(ftscore: &overlay::Overlay) -> Option<[(i32, f32); 5]> {
    let mut d = [(0, 0.0f32); 5];
    for (k, v) in d.iter_mut().enumerate() {
        let lod = i32::from_le_bytes(ftscore.at(0x3E13A0 + 4 * k as u32, 4)?.try_into().ok()?);
        let age = f32::from_le_bytes(ftscore.at(0x3E13E0 + 4 * k as u32, 4)?.try_into().ok()?);
        *v = (lod, age);
    }
    Some(d)
}

/// The row-major product a * b as the port's sceVu0MulMatrix(out, b, a) computes it (each lane
/// ((a0 b0 + a1 b4) + a2 b8) + a3 b12).
pub fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0; 16];
    for r in 0..4 {
        let (x, y, z, w) = (a[r * 4], a[r * 4 + 1], a[r * 4 + 2], a[r * 4 + 3]);
        for c in 0..4 {
            let mut acc = b[c] * x;
            acc += b[4 + c] * y;
            acc += b[8 + c] * z;
            o[r * 4 + c] = acc + b[12 + c] * w;
        }
    }
    o
}

pub const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `CMatrix::Transform(in, out, 1)` (the port's: ACC = r0 x; += r1 y; += r2 z; + r3).
fn transform(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let mut acc = m[k] * p[0];
        acc += m[4 + k] * p[1];
        acc += m[8 + k] * p[2];
        acc + m[12 + k] * 1.0
    })
}

/// zmath.h's TransformVectors (the rotation only: ACC = r0 x; += r1 y; out = ACC + r2 z).
fn transform_vec(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let mut acc = m[k] * p[0];
        acc += m[4 + k] * p[1];
        acc + m[8 + k] * p[2]
    })
}

/// zparticle.h's FastExp.
pub fn fast_exp(mut x: f32) -> f32 {
    let neg = if x < 0.0 {
        x = -x;
        true
    } else {
        false
    };
    let mut n = 0;
    while x > 0.5 {
        n += 1;
        x *= 0.5;
    }
    let mut r = 1.0f32 + x * (0.5f32 + x * (0.333_333f32 + x * (0.25f32 + x * (0.2f32 + (0.166_666f32 + x) * x))));
    while n != 0 {
        n -= 1;
        r *= r;
    }
    if neg { 1.0 / r } else { r }
}

/// The particle system's state.
#[derive(Clone, Debug)]
pub struct System {
    pub props: Vec<Option<Props>>,
    /// `Source::list`, in its order (Create appends).
    pub sources: Vec<Source>,
    /// The instances' slots (each `new Instance` once; a recycled one keeps its words).
    pub insts: Vec<Inst>,
    /// `Instance::m_instance_pool`: a stack, its head last.
    pub pool: Vec<usize>,
    /// (lane n39) The fresh slots the mission's first `func_00327E40(2000)` left at the pool's bottom, made when
    /// [`System::pool`] runs dry (a slot new from the heap either way: unknown words). Counted for the next fill.
    pub bottom_fresh: usize,
    /// `Instance::list`: its head first.
    pub live: VecDeque<usize>,
    pub rand: Rand,
    pub age_factor: f32,
    /// Lane M14: a fresh slot's rotated angle (`m_10[0]`) where the port clears it (its bits);
    /// `None`: the heap's, unknown.
    pub fresh_angle: Option<u32>,
    pub frequency_factor: f32,
    pub distance_factor: f32,
    pub ref_pos: [f32; 3],
    /// The 18 range defaults (`range_defaults`; `None`: those words unknown).
    pub defaults: Option<[f32; 18]>,
    /// The world camera's far plane (func_0032AB20's `m_distance`), the host's each frame.
    pub far: Option<f32>,
    pub wind: Wind,
    /// Whether the wind's state is the game's (lost when RenderWorld ticked it where the record
    /// does not say with which draws: a paused stretch).
    pub wind_known: bool,
    /// `m_dT` (Instance::List::Tick's step).
    pub m_dt: f32,
    /// Lane pworld7: `m_dyntexlist`'s textures (zparticle.cpp, 0x45C460: the list RenderWorld's alpha buffer takes),
    /// each added once (`Add(tex, true)`) in the order a PARTICLE_SOURCE first named it -- its random list or its
    /// texture sequence (AddDynTexture) -- a name no library has left out (the caller's: mzanim) -- and kept until the mission's close (FlushDynTexList). Held to the
    /// records' `[ms] P` lists where only the mission's sources ran (the weapons' effects add theirs: not modelled).
    pub dyn_tex: Vec<Tex>,
}

impl System {
    pub fn new(defaults: Option<[f32; 18]>) -> System {
        System {
            props: vec![],
            sources: vec![],
            insts: vec![],
            pool: vec![],
            bottom_fresh: 2000,
            live: VecDeque::new(),
            rand: Rand { state: 0, draws: 0 },
            age_factor: 1.0,
            fresh_angle: None,
            frequency_factor: 1.0,
            distance_factor: 1.0,
            ref_pos: [0.0; 3],
            defaults,
            far: None,
            wind: Wind::default(),
            wind_known: true,
            m_dt: 0.0,
            dyn_tex: vec![],
        }
    }

    fn props_new(&mut self, p: Props) -> usize {
        if let Some(i) = self.props.iter().position(Option::is_none) {
            self.props[i] = Some(p);
            return i;
        }
        self.props.push(Some(p));
        self.props.len() - 1
    }

    pub fn prop(&self, i: usize) -> &Props {
        self.props[i].as_ref().expect("a live Props")
    }

    fn prop_mut(&mut self, i: usize) -> &mut Props {
        self.props[i].as_mut().expect("a live Props")
    }

    /// `Props::DecRefCount(1)`.
    fn props_dec(&mut self, i: usize) {
        let p = self.prop_mut(i);
        p.refc -= 1;
        if p.refc <= 0 {
            self.props[i] = None;
        }
    }

    /// `m_props = m_props->Branch()`: a copy when others share them.
    pub fn branch(&mut self, s: usize) -> usize {
        let i = self.sources[s].props;
        if self.prop(i).refc > 1 {
            self.props_dec(i);
            let mut c = self.prop(i).clone();
            c.refc = 1;
            let n = self.props_new(c);
            self.sources[s].props = n;
            return n;
        }
        i
    }

    /// `func_0032AB20(source)`: the defaults (`far` the world camera's far plane).
    fn defaults(&mut self, s: usize, far: Option<f32>) {
        let props = self.props_new(Props::default());
        let d = self.defaults;
        let src = &mut self.sources[s];
        if src.byte(off::ACTIVE) != 0 || src.known[0] & 0xFF == 0 {
            // an unknown m_active is tested too: either way it ends 0, m_goodPos 0
            src.set_byte(off::ACTIVE, 0);
            src.set_byte(off::GOOD_POS, 0);
        }
        src.set_byte(off::DRAW_TYPE, 0);
        src.set_f(off::STREAK_LEN, 1.0);
        src.set_f(off::STREAK_FADE, 0.3);
        src.set_byte(off::SHUTTING_OFF, 0);
        src.set_byte(off::GOOD_POS, 0);
        src.set_byte(off::DIST_INTERVAL, 0);
        src.set_f(off::PERIOD, 1.0);
        src.set_f(off::INV_PERIOD, 1.0);
        src.set_i(off::NUM_PERIODS, -1);
        src.set_f(off::PHASE, 0.0);
        src.set_i(off::NUMBER, 1);
        match far {
            Some(f) => src.set_f(off::DISTANCE, f * f),
            None => src.unknown_at(off::DISTANCE, 1),
        }
        src.node = None;
        src.set_i(off::NODE, 0);
        src.set_byte(off::PER_PARTICLE_VEL, 0);
        let slots = (0..6).map(|k| off::PERTURB_POS + 4 * k).chain((0..6).map(|k| off::PERTURB_VEL + 4 * k)).chain([
            off::RADIUS,
            off::RADIUS + 4,
            off::LIFESPAN,
            off::LIFESPAN + 4,
            off::INITIAL_AGE,
            off::INITIAL_AGE + 4,
        ]);
        for (k, o) in slots.enumerate() {
            match d {
                Some(d) => src.set_f(o, d[k]),
                None => src.unknown_at(o, 1),
            }
        }
        src.set_p3(off::OFFSET, [0.0; 3]);
        src.set_p3(off::LOCAL_VEL, [0.0; 3]);
        src.set_p3(off::WORLD_VEL, [0.0; 3]);
        src.set_byte(off::INHERIT_VEL, 0);
        src.props = props;
        src.set_i(off::REFCOUNT, 0);
        src.set_i(off::W134, 0);
        src.set_byte(off::FOV_FLAG, 1);
        src.set_byte(off::LANDMARK, 0);
        src.set_i(off::TINT, 0);
        for k in 0..3 {
            src.set_byte(off::B14 + k, 1);
        }
        src.set_byte(off::DO_AGE_LOD, 1);
        src.set_byte(off::DO_SPAWN_LOD, 1);
        src.set_byte(off::FREEZABLE, 1);
        src.set_byte(off::FROZEN, 0);
    }

    /// `Particle::Source::Create()`: a new 0x138 bytes (the heap's), its constructor (the texture
    /// vector, no collision node), the defaults; appended to `Source::list`.
    pub fn create(&mut self) -> usize {
        let mut s = Source { w: [0; WORDS], known: [0; WORDS], props: 0, textures: vec![], node: None, deleted: false };
        s.set_i(off::DI_NODE, 0);
        for k in 0..6 {
            s.set_i(off::DI_NODE + 4 + 4 * k, 0);
        }
        s.set_i(off::PARTICLE_EX, 0);
        s.set_byte(off::HAS_BBOX, 0);
        self.sources.push(s);
        let i = self.sources.len() - 1;
        self.defaults(i, self.far);
        i
    }

    /// `Source::SetActive(on)`.
    pub fn set_active(&mut self, s: usize, on: bool) {
        let src = &mut self.sources[s];
        let b = on as u8;
        if src.byte(off::ACTIVE) != b || src.known[0] & 0xFF == 0 {
            src.set_byte(off::ACTIVE, b);
            if on {
                src.set_byte(off::SHUTTING_OFF, 0);
            } else {
                src.set_byte(off::GOOD_POS, 0);
            }
        }
    }

    /// `func_00329AB0`: the source shut off (its anim stopped), unless it has stopped already
    /// (`func_00270BC0`: neither active nor shutting off).
    pub fn shut_off(&mut self, s: usize) {
        let src = &mut self.sources[s];
        if src.byte(off::ACTIVE) != 0 || src.byte(off::SHUTTING_OFF) != 0 {
            src.set_byte(off::SHUTTING_OFF, 1);
        }
    }

    /// (lane n39) `delete source` (`Source::~Source`, CZAnim::DeleteParticleSources): off the list, its instances
    /// recycled head to tail (`Instance::List::RemoveSource`), its properties given up. A collision node (`m_diNode`)
    /// and an extension (`m_particleEx`) are not modelled here.
    pub fn delete_source(&mut self, s: usize) {
        if self.sources[s].deleted {
            return;
        }
        let mut keep = VecDeque::with_capacity(self.live.len());
        while let Some(i) = self.live.pop_front() {
            if self.insts[i].source == Some(s) {
                self.recycle(i);
            } else {
                keep.push_back(i);
            }
        }
        self.live = keep;
        let p = self.sources[s].props;
        if self.props.get(p).is_some_and(Option::is_some) {
            self.props_dec(p);
        }
        self.sources[s].deleted = true;
    }

    /// (lane n39) `func_00327E40(n)` (OnMissionStart, CMPExitState::UnInit): the pool filled to `n` slots, each new one
    /// recycled onto its head -- above what the pool held (a slot new from the heap: its words unknown).
    pub fn fill_pool(&mut self, n: usize) {
        let mut count = self.pool.len() + self.bottom_fresh;
        while count < n {
            self.insts.push(Inst::default());
            self.pool.push(self.insts.len() - 1);
            count += 1;
        }
    }

    /// (lane n39) `func_00326FB0` (_OnMissionComplete): every live instance aged past its life (`0.01 + m_lifespan`):
    /// the next list tick recycles them all.
    pub fn expire_all(&mut self) {
        for &i in &self.live {
            let it = &mut self.insts[i];
            it.age = 0.01f32 + it.life;
        }
    }

    /// `func_00270BC0`'s negation: still emitting or fading out.
    pub fn live_source(&self, s: usize) -> bool {
        let src = &self.sources[s];
        src.byte(off::ACTIVE) != 0 || src.byte(off::SHUTTING_OFF) != 0
    }

    /// `Instance::Expire` then Recycle: the counts dropped, the slot back on the pool.
    fn recycle(&mut self, i: usize) {
        if let Some(p) = self.insts[i].props.take() {
            self.props_dec(p);
        }
        if let Some(s) = self.insts[i].source.take() {
            let src = &mut self.sources[s];
            let n = src.i(off::REFCOUNT) - 1;
            src.set_i(off::REFCOUNT, n);
        }
        self.pool.push(i);
    }

    /// `Instance::Tick(dT)` (the instance's own step; `m_dt` the list's).
    fn inst_tick(&mut self, i: usize, dt: f32) -> Result<(), String> {
        let s = self.insts[i].source.ok_or("an instance with no source ticked")?;
        if self.sources[s].byte(off::FROZEN) != 0 {
            return Ok(());
        }
        let ty = self.sources[s].byte(off::DRAW_TYPE);
        let pi = self.insts[i].props.ok_or("an instance with no properties")?;
        let (accel, friction, wf) = {
            let p = self.prop(pi);
            (p.accel, p.friction, p.wind_factor)
        };
        let wind = self.wind.wind;
        let wind_known = self.wind_known;
        let mdt = self.m_dt;
        let it = &mut self.insts[i];
        it.age += dt;
        if it.age < it.life {
            if ty == 1 {
                // the angle (m_10's first word) is never written by the constructor: the slot's last
                // value, unknown in a slot new from the heap -- carried unknown (lane M13: the
                // caller may take it from the record's buffer) while the spin and its rate tick on
                let (Some(b), Some(c)) = (it.m10[1], it.m10[2]) else {
                    return Err("a rotated instance's spin or rate not known".into());
                };
                let (b, c) = (f32::from_bits(b), f32::from_bits(c));
                let na = it.m10[0].map(|a| f32::from_bits(a) + mdt * b);
                let old = b;
                let mut nb = old + mdt * c;
                let mut nc = c;
                if (old > 0.0 || nb > 0.0) && (old < 0.0 || nb < 0.0) {
                    nb = 0.0;
                    nc = 0.0;
                }
                it.m10[0] = na.map(f32::to_bits);
                it.m10[1] = Some(nb.to_bits());
                it.m10[2] = Some(nc.to_bits());
            } else if ty == 3 {
                for k in 0..4 {
                    it.m10[k] = Some(it.pos[k].to_bits());
                }
            }
            for k in 0..3 {
                it.pos[k] += it.vel[k] * mdt;
            }
            for k in 0..3 {
                it.vel[k] += accel[k] * mdt;
            }
            if friction != 0.0 {
                if wf != 0.0 && !wind_known {
                    it.known = false;
                }
                let f = if nc("exp") { (-friction * mdt).exp() } else { fast_exp(-friction * mdt) };
                for k in 0..3 {
                    let w = wind[k] * wf;
                    let mut d = it.vel[k] - w;
                    d *= f;
                    it.vel[k] = w + d;
                }
            }
        }
        Ok(())
    }

    fn alive(&self, i: usize) -> bool {
        self.insts[i].age < self.insts[i].life
    }

    /// `Instance::List::Tick(dT)`: the dead recycled, the live ticked (at the LOD's age rate when
    /// their source asks).
    pub fn instances_tick(&mut self, dt: f32) -> Result<(), String> {
        self.m_dt = dt;
        while let Some(&h) = self.live.front() {
            if self.alive(h) {
                break;
            }
            self.live.pop_front();
            self.recycle(h);
        }
        let mut k = 0;
        while k < self.live.len() {
            let i = self.live[k];
            let age_lod = self.insts[i].source.is_some_and(|s| self.sources[s].byte(off::DO_AGE_LOD) != 0);
            let d = if age_lod { dt * self.age_factor } else { dt };
            self.inst_tick(i, d)?;
            k += 1;
            while k < self.live.len() && !self.alive(self.live[k]) {
                let d = self.live.remove(k).unwrap();
                self.recycle(d);
            }
        }
        Ok(())
    }

    /// `Instance::Instance(pos, vel, rot, f, life, age, tex, props, source)` into a slot off the
    /// pool, else a new one (whose m_10 is the heap's: unknown).
    #[allow(clippy::too_many_arguments)]
    fn new_instance(&mut self, pos: [f32; 4], vel: [f32; 4], f: f32, life: f32, age: f32, tex: Option<Tex>, props: usize, s: usize) {
        let i = match self.pool.pop() {
            Some(i) => i,
            None => {
                self.bottom_fresh = self.bottom_fresh.saturating_sub(1);
                self.insts.push(Inst::default());
                self.insts.len() - 1
            }
        };
        let ty = self.sources[s].byte(off::DRAW_TYPE);
        let rot = [self.sources[s].f(off::MIN_ROT), self.sources[s].f(off::MIN_ROT + 4), self.sources[s].f(off::MIN_ROT + 8), self.sources[s].f(off::MIN_ROT + 12)];
        let fresh_angle = self.fresh_angle;
        let it = &mut self.insts[i];
        if it.m10[0].is_none() && let Some(a) = fresh_angle {
            // lane M14: a slot whose m_10 nothing wrote since the pool made it (new, or a particle
            // neither rotated nor streaked before): the port's Z_PORT 0
            it.m10[0] = Some(a);
        }
        it.source = Some(s);
        it.tex = tex;
        it.age = age;
        it.props = Some(props);
        it.m44 = f;
        it.life = life;
        it.inv_life = 1.0 / life;
        it.pos = pos;
        it.vel = vel;
        it.known = true;
        if ty == 1 {
            let a = self.rand.next() as f32;
            let b = self.rand.next() as f32;
            let it = &mut self.insts[i];
            it.m10[1] = Some((rot[0] + (rot[1] - rot[0]) * (a * 4.656613e-10f32)).to_bits());
            it.m10[2] = Some((rot[2] + (rot[3] - rot[2]) * (b * 4.656613e-10f32)).to_bits());
        } else if ty == 3 {
            for k in 0..4 {
                it.m10[k] = Some(pos[k].to_bits());
            }
        }
        self.prop_mut(props).refc += 1;
        if nc("tail") {
            self.live.push_back(i);
        } else {
            self.live.push_front(i);
        }
        let src = &mut self.sources[s];
        let n = src.i(off::REFCOUNT) + 1;
        src.set_i(off::REFCOUNT, n);
    }

    /// `Source::Tick(dT)`, the node's world matrix given (`BuildMTW` of a unit matrix: `None` for
    /// a source with no node). The source's pos/vel words not known are refused.
    pub fn source_tick(&mut self, s: usize, dt: f32, mtw: Option<[f32; 16]>) -> Result<(), String> {
        if self.sources[s].byte(off::ACTIVE) == 0 {
            return Ok(());
        }
        if self.sources[s].byte(off::SHUTTING_OFF) != 0 {
            if self.sources[s].i(off::REFCOUNT) <= 0 {
                self.sources[s].textures.clear();
                let p = self.sources[s].props;
                self.props_dec(p);
                // the defaults read the world camera's far plane again
                self.defaults(s, self.far);
            }
            return Ok(());
        }
        let src = &self.sources[s];
        let need = [(off::OFFSET, 3), (off::PERIOD, 2), (off::PHASE, 1), (off::NUM_PERIODS, 1)];
        for (o, n) in need {
            if !src.known_at(o, n) {
                return Err(format!("source {s}: word {o:#x} not known"));
            }
        }
        let offset = src.p3(off::OFFSET);
        let has_node = src.node.is_some();
        let new_pos = if has_node {
            let m = mtw.ok_or_else(|| format!("source {s}: its node's world matrix not known"))?;
            let mtw = mul(&IDENTITY, &m);
            transform(&mtw, offset)
        } else {
            offset
        };
        let mtw = mtw.map(|m| mul(&IDENTITY, &m));
        let props_i = src.props;
        let src = &mut self.sources[s];
        src.set_f(off::FILLED_VOLUME, 0.0);
        let old = src.p3(off::OLD_POS);
        let old_known = src.known_at(off::OLD_POS, 3);
        if old_known {
            src.set_p3(off::BBOX_MIN, old);
            src.set_p3(off::BBOX_MAX, old);
        } else {
            src.unknown_at(off::BBOX_MIN, 6);
        }
        if src.known[0] & 0xFF00 == 0 {
            return Err(format!("source {s}: m_goodPos not known"));
        }
        if src.byte(off::GOOD_POS) != 0 {
            if !old_known {
                return Err(format!("source {s}: m_oldPosW not known"));
            }
            let mut delta = [new_pos[0] - old[0], new_pos[1] - old[1], new_pos[2] - old[2]];
            let old_phase = src.f(off::PHASE);
            let mut phase = old_phase;
            let num_periods = src.i(off::NUM_PERIODS);
            if num_periods != 0 {
                if src.byte(off::DIST_INTERVAL) != 0 && !nc("dist") {
                    let len = delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2];
                    if len < 40000.0 {
                        let sq = len.sqrt();
                        phase += sq * self.frequency_factor;
                    }
                } else {
                    phase += dt * self.frequency_factor;
                }
            } else {
                phase = 0.0;
            }
            let inv_period = src.f(off::INV_PERIOD);
            let period = src.f(off::PERIOD);
            let periods = phase * inv_period;
            let n = periods as i32;
            let mut count = n;
            phase -= period * n as f32;
            src.set_f(off::PHASE, phase);
            if n != 0 {
                let left = num_periods;
                if left != -1 {
                    if n <= left {
                        src.set_i(off::NUM_PERIODS, left - n);
                    } else {
                        src.set_i(off::NUM_PERIODS, 0);
                        count = left;
                        src.set_f(off::PHASE, 0.0);
                    }
                }
            }
            src.set_byte(off::FROZEN, 0);
            src.set_byte(off::OUT_OF_RANGE, 0);
            if !src.known_at(off::DISTANCE, 1) {
                return Err(format!("source {s}: m_distance not known"));
            }
            let mut range = src.f(off::DISTANCE);
            let inf = 3.402_823_5e38f32;
            let mut out = false;
            if range != inf {
                let far2 = self.prop(props_i).far2;
                range = if range < far2 { range } else { far2 };
                let limit = self.distance_factor * range;
                let r = self.ref_pos;
                let d = [old[0] - r[0], old[1] - r[1], old[2] - r[2]];
                if !(d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < limit) {
                    out = true;
                }
            }
            {
                let f = DT_FRAME.load(std::sync::atomic::Ordering::Relaxed);
                if n != 0 && std::env::var("N63E").is_ok_and(|v| v.split('-').map(|x| x.parse::<i64>().unwrap_or(-1)).collect::<Vec<_>>().windows(2).any(|w| f >= w[0] && f <= w[1])) {
                    let r = self.ref_pos;
                    let d = [old[0] - r[0], old[1] - r[1], old[2] - r[2]];
                    eprintln!("[n63r] {f} src {s} n {n} dist {} far2 {} df {} d2 {} out {out} ref {:?} at {:?}", self.sources[s].f(off::DISTANCE), self.prop(props_i).far2, self.distance_factor, d[0]*d[0]+d[1]*d[1]+d[2]*d[2], r, old);
                }
            }
            let src = &mut self.sources[s];
            if out {
                if src.byte(off::FREEZABLE) != 0 {
                    src.set_byte(off::FROZEN, 1);
                }
                src.set_byte(off::OUT_OF_RANGE, 1);
            } else if n != 0 {
                self.emit(s, dt, periods, old_phase, count, &mut delta, old, mtw)?;
            }
        }
        let src = &mut self.sources[s];
        src.set_p3(off::OLD_POS, new_pos);
        src.set_byte(off::GOOD_POS, 1);
        Ok(())
    }

    /// Source::Tick's emission: `count` periods' particles, each placed along the tick by its share.
    #[allow(clippy::too_many_arguments)]
    fn emit(&mut self, s: usize, dt: f32, periods: f32, old_phase: f32, count: i32, delta: &mut [f32; 3], old: [f32; 3], mtw: Option<[f32; 16]>) -> Result<(), String> {
        {
            let f = DT_FRAME.load(std::sync::atomic::Ordering::Relaxed);
            if std::env::var("N63E").is_ok_and(|v| v.split('-').map(|x| x.parse::<i64>().unwrap_or(-1)).collect::<Vec<_>>().windows(2).any(|w| f >= w[0] && f <= w[1])) {
                let src = &self.sources[s];
                eprintln!("[n63e] {f} src {s} count {count} periods {periods} node {:?} props {} tex {:?} mtw {}", src.node, src.props, src.textures.first().map(|t| String::from_utf8_lossy(t).to_string()), mtw.is_some());
            }
        }
        let src = &self.sources[s];
        for (o, n, what) in [
            (off::PERTURB_POS, 6, "the position's perturbation"),
            (off::PERTURB_VEL, 6, "the velocity's perturbation"),
            (off::RADIUS, 2, "the radius"),
            (off::LIFESPAN, 2, "the life"),
            (off::INITIAL_AGE, 2, "the initial age"),
            (off::LOCAL_VEL, 3, "the local velocity"),
            (off::WORLD_VEL, 3, "the world velocity"),
        ] {
            if !src.known_at(o, n) {
                return Err(format!("source {s}: {what} not known"));
            }
        }
        let ppv = src.byte(off::PER_PARTICLE_VEL) != 0;
        let inherit = src.byte(off::INHERIT_VEL) != 0;
        let has_node = src.node.is_some();
        let local = src.p3(off::LOCAL_VEL);
        let world = src.p3(off::WORLD_VEL);
        let inv_period = src.f(off::INV_PERIOD);
        let number = src.i(off::NUMBER);
        let props = src.props;
        let accel = self.prop(props).accel;
        let ntex = src.textures.len() as u32;
        let mut tex: Option<Tex> = None;
        let mut pos = [0.0f32; 3];
        if !ppv {
            pos = if has_node { transform_vec(mtw.as_ref().unwrap(), local) } else { local };
            for k in 0..3 {
                pos[k] += world[k];
            }
        }
        let step = dt / periods;
        let start = dt - step * (1.0 - old_phase * inv_period);
        let inv = 1.0 / dt;
        for d in delta.iter_mut() {
            *d *= inv;
        }
        let mut pos2 = [0.0f32; 3];
        for i in 0..count {
            if ntex != 0 {
                let r = self.rand.next() as u32;
                tex = Some(self.sources[s].textures[(r % ntex) as usize].clone());
            }
            let t = start - i as f32 * step;
            if !ppv {
                for k in 0..3 {
                    pos2[k] = pos[k] + t * accel[k];
                }
            }
            for _ in 0..number {
                let src = &self.sources[s];
                let life = src.range(off::LIFESPAN, &mut self.rand);
                let age = self.age_factor * (t + src.range(off::INITIAL_AGE, &mut self.rand));
                if age < life {
                    let mut vel = [0.0f32; 4];
                    let early: Option<[f32; 3]> = nc("order").then(|| std::array::from_fn(|k| src.range(off::PERTURB_POS + 8 * k, &mut self.rand)));
                    if ppv {
                        let mut p = [0.0f32; 3];
                        for k in 0..3 {
                            p[k] = local[k] + src.range(off::PERTURB_VEL + 8 * k, &mut self.rand);
                        }
                        if has_node {
                            p = transform_vec(mtw.as_ref().unwrap(), p);
                        }
                        pos = p;
                        for k in 0..3 {
                            vel[k] = pos[k] + world[k] + t * accel[k];
                        }
                    } else {
                        for k in 0..3 {
                            vel[k] = pos2[k] + src.range(off::PERTURB_VEL + 8 * k, &mut self.rand);
                        }
                    }
                    let mut p = [0.0f32; 4];
                    for k in 0..3 {
                        p[k] = old[k] + match early {
                            Some(e) => e[k],
                            None => src.range(off::PERTURB_POS + 8 * k, &mut self.rand),
                        };
                    }
                    let mut v = [0.0f32; 4];
                    for k in 0..3 {
                        v[k] = delta[k] + vel[k];
                    }
                    for k in 0..3 {
                        p[k] += t * v[k];
                    }
                    if inherit {
                        vel = v;
                    }
                    // the rotation's three draws (passed to the constructor, unused there)
                    for _ in 0..3 {
                        self.rand.next();
                    }
                    let radius = src.range(off::RADIUS, &mut self.rand);
                    self.new_instance(p, vel, radius, life, age, tex.clone(), props, s);
                }
            }
        }
        Ok(())
    }

    /// `Instance::Render()` of every live instance in the list's order (`Particle::Render`): the
    /// buffer's elements. `cam` the camera's position; `fov` the camera's TestFOV of eight
    /// corners (2: out of view), for a source not ALL_IN.
    pub fn render(&mut self, cam: [f32; 3], fov: &mut dyn FnMut(&[[f32; 4]; 8]) -> Option<i32>) -> Result<Vec<Elem>, String> {
        let mut out = vec![];
        let live: Vec<usize> = self.live.iter().copied().collect();
        for i in live {
            let it = &self.insts[i];
            let s = it.source.ok_or("a live instance with no source")?;
            if self.sources[s].byte(off::FROZEN) != 0 || !(it.age < it.life) {
                continue;
            }
            let d = [it.pos[0] - cam[0], it.pos[1] - cam[1], it.pos[2] - cam[2]];
            let dist = {
                let (x, y, z) = (d[0] * d[0], d[1] * d[1], d[2] * d[2]);
                (x + y) + z
            };
            let age = it.age * it.inv_life;
            let pi = it.props.ok_or("a live instance with no properties")?;
            let p = self.prop(pi);
            let scale = p.scale(age) * it.m44;
            let pos = it.pos;
            // CheckExtents (the box: only a source with one)
            let src = &mut self.sources[s];
            if src.byte(off::HAS_BBOX) != 0 {
                let (mn, mx) = (src.p3(off::BBOX_MIN), src.p3(off::BBOX_MAX));
                let lo: [f32; 3] = std::array::from_fn(|k| if mn[k] < pos[k] { mn[k] } else { pos[k] });
                let hi: [f32; 3] = std::array::from_fn(|k| if mx[k] > pos[k] { mx[k] } else { pos[k] });
                src.set_p3(off::BBOX_MIN, lo);
                src.set_p3(off::BBOX_MAX, hi);
                src.set_f(off::FILLED_VOLUME, scale * scale);
            }
            let p = self.prop(pi);
            let opacity = p.opacity(dist);
            if opacity <= 0.01 {
                continue;
            }
            let src = &self.sources[s];
            if src.known[0] & 0xFF00_0000 == 0 {
                return Err(format!("source {s}: m_outOfRange not known at a render"));
            }
            if src.byte(off::OUT_OF_RANGE) != 0 {
                continue;
            }
            let fovf = src.byte(off::FOV_FLAG);
            if fovf == 2 {
                continue;
            }
            if fovf != 1 {
                let (x0, x1) = (pos[0] - scale, pos[0] + scale);
                let (y0, y1) = (pos[1] - scale, pos[1] + scale);
                let (z0, z1) = (pos[2] - scale, pos[2] + scale);
                let c = [
                    [x0, y0, z1, 1.0],
                    [x0, y0, z0, 1.0],
                    [x1, y0, z0, 1.0],
                    [x1, y0, z1, 1.0],
                    [x0, y1, z1, 1.0],
                    [x0, y1, z0, 1.0],
                    [x1, y1, z0, 1.0],
                    [x1, y1, z1, 1.0],
                ];
                match fov(&c) {
                    Some(2) => continue,
                    Some(_) => {}
                    None => return Err("a particle's view test: no camera".into()),
                }
            }
            if out.len() >= 5000 {
                continue;
            }
            let mut color = p.color(age);
            if color[3] <= 0.01 {
                continue;
            }
            color[3] *= opacity;
            for c in color.iter_mut() {
                *c *= 128.0;
            }
            let tex = match &self.insts[i].tex {
                Some(t) => Some(t.clone()),
                None => p.texture(age).cloned(),
            };
            out.push(Elem { color, scale, tex, depth: dist, inst: i, source: s });
        }
        Ok(out)
    }

    /// The source's PARTICLE_SOURCE command (`zAnimParticleSourceTick`): `rec` the command's
    /// record; `arg_pnt` the anim's point arguments by type (5 a point, 6 a direction, 7 a
    /// velocity); `node` the command's node (`GetNode(cmd->node)`), `node_world` its place
    /// (TransformToWorld of the origin); `texture` a name index's texture (`GetTexture`); `model`
    /// a name index's name.
    #[allow(clippy::too_many_arguments)]
    pub fn command(
        &mut self,
        s: usize,
        rec: &[u8],
        arg_pnt: &dyn Fn(u8) -> Option<[f32; 3]>,
        node: Option<usize>,
        node_world: Option<[f32; 3]>,
        texture: &dyn Fn(usize) -> Option<Tex>,
        model: &dyn Fn(usize) -> Option<Vec<u8>>,
    ) -> Result<(), String> {
        let w = |o: usize| u32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        let h = |o: usize| u16::from_le_bytes([rec[o], rec[o + 1]]);
        let f = |o: usize| f32::from_bits(w(o));
        let (flags, flags2) = (w(4), w(8));
        let ty = rec[0x13] & 0xF;
        if flags & 1 != 0 {
            self.set_active(s, flags & 2 != 0);
        }
        let src = &mut self.sources[s];
        if ty != 4 {
            src.set_byte(off::DRAW_TYPE, ty);
            if ty == 3 {
                let o = h(0xD0) as usize;
                if o > 0 {
                    src.set_f(off::STREAK_LEN, f(o));
                    src.set_f(off::STREAK_FADE, f(o + 4));
                }
            } else if ty == 1 {
                let o = h(0xCE) as usize;
                let v = if o > 0 { [f(o), f(o + 4), f(o + 8), f(o + 12)] } else { [0.0; 4] };
                for (k, x) in v.iter().enumerate() {
                    src.set_f(off::MIN_ROT + 4 * k, *x);
                }
            }
        }
        if flags & 0x10 != 0 {
            src.node = node;
            src.set_i(off::NODE, node.is_some() as i32);
            src.known[off::NODE / 4] = 0;
            src.set_byte(off::GOOD_POS, 0);
        }
        let mut pos = [0.0f32; 3];
        let mut moved = false;
        if flags & 8 != 0 {
            if let Some(p) = arg_pnt(5) {
                pos = [pos[0] + p[0], pos[1] + p[1], pos[2] + p[2]];
                moved = true;
            }
        }
        if flags & 4 != 0 {
            pos = [pos[0] + f(0x14), pos[1] + f(0x18), pos[2] + f(0x1C)];
            moved = true;
        }
        let mut unknown_pos = false;
        if flags & 0x20 != 0 && node.is_some() {
            match node_world {
                Some(p) => pos = [pos[0] + p[0], pos[1] + p[1], pos[2] + p[2]],
                None => unknown_pos = true,
            }
            moved = true;
        }
        if moved && flags2 & 8 != 0 && h(0xC4) > 0 {
            let o = h(0xC4) as usize;
            for k in 0..3 {
                let r = 4.656613e-10f32 * self.rand.next() as f32;
                pos[k] += f(o + 4 * k) + f(o + 12 + 4 * k) * r;
            }
        }
        let src = &mut self.sources[s];
        if moved {
            if unknown_pos {
                src.unknown_at(off::OFFSET, 3);
            } else {
                src.set_p3(off::OFFSET, pos);
            }
            src.set_byte(off::GOOD_POS, 0);
        }
        let scale = |v: [f32; 3], k: f32| [v[0] * k, v[1] * k, v[2] * k];
        // CPnt3D::Normalize (a zero vector left as it is)
        let normalize = |v: [f32; 3]| {
            let (x, y, z) = (v[0] * v[0], v[1] * v[1], v[2] * v[2]);
            let l = ((x + y) + z).sqrt();
            if l == 0.0 {
                return v;
            }
            let q = 1.0 / l;
            [v[0] * q, v[1] * q, v[2] * q]
        };
        // CPnt3D::Reflect(n): n * (-2 * Dot(v, n)), then v added (lane M13: a hit's spray off the
        // surface, the round's direction reflected in the hit's normal)
        let reflect = |v: [f32; 3], n: [f32; 3]| {
            let d = (v[0] * n[0] + v[1] * n[1]) + v[2] * n[2];
            let k = -2.0 * d;
            [n[0] * k + v[0], n[1] * k + v[1], n[2] * k + v[2]]
        };
        let velocity = |flag_vel: u32, flag_dir: u32, flag_plane: u32, norm: u32, base: usize| -> Result<Option<[f32; 3]>, String> {
            if flags2 & flag_vel != 0 {
                return Ok(arg_pnt(7).map(|a| scale(a, f(base))));
            }
            if flags2 & flag_dir != 0 {
                let Some(a) = arg_pnt(6) else { return Ok(None) };
                let mut v = if flags2 & norm != 0 { normalize(a) } else { a };
                if flags2 & flag_plane != 0 && let Some(p) = arg_pnt(7) {
                    v = reflect(v, p);
                }
                return Ok(Some(scale(v, f(base))));
            }
            if flags2 & flag_plane != 0 {
                let Some(a) = arg_pnt(6) else { return Ok(None) };
                let v = if flags2 & norm != 0 { normalize(a) } else { a };
                let mut v = scale(v, f(base));
                if let Some(p) = arg_pnt(7) {
                    v = reflect(v, p);
                }
                return Ok(Some(v));
            }
            Ok(None)
        };
        let lv = velocity(2, 0x40, 0x100, 0x400, 0x20)?;
        let src = &mut self.sources[s];
        if let Some(v) = lv {
            src.set_p3(off::LOCAL_VEL, v);
        } else if flags2 & (2 | 0x40 | 0x100) == 0 && flags & 0x40 != 0 {
            src.set_p3(off::LOCAL_VEL, [f(0x20), f(0x24), f(0x28)]);
        }
        let wv = velocity(4, 0x80, 0x200, 0x800, 0x2C)?;
        let src = &mut self.sources[s];
        if let Some(v) = wv {
            src.set_p3(off::WORLD_VEL, v);
        } else if flags2 & (4 | 0x80 | 0x200) == 0 && flags & 0x80 != 0 {
            src.set_p3(off::WORLD_VEL, [f(0x2C), f(0x30), f(0x34)]);
        }
        if flags2 & 0x10 != 0 {
            src.set_byte(off::INHERIT_VEL, (flags2 & 0x20 != 0) as u8);
        }
        if flags2 & 0x80000 != 0 {
            src.set_byte(off::PER_PARTICLE_VEL, 1);
        }
        let ranges = [
            (0x100, off::PERTURB_VEL, 0x38),
            (0x200, off::PERTURB_VEL + 8, 0x40),
            (0x400, off::PERTURB_VEL + 16, 0x48),
            (0x800, off::PERTURB_POS, 0x50),
            (0x1000, off::PERTURB_POS + 8, 0x58),
            (0x2000, off::PERTURB_POS + 16, 0x60),
        ];
        for (bit, at, from) in ranges {
            if flags & bit != 0 {
                src.set_f(at, f(from));
                src.set_f(at + 4, f(from + 4));
            }
        }
        if flags & 0x4000 != 0 {
            src.set_byte(off::DIST_INTERVAL, 1);
            let p = f(0x80);
            src.set_f(off::PERIOD, p);
            src.set_f(off::INV_PERIOD, 1.0 / p);
        }
        if flags & 0x8000 != 0 {
            src.set_byte(off::DIST_INTERVAL, 0);
            let p = f(0x80);
            src.set_f(off::PERIOD, p);
            src.set_f(off::INV_PERIOD, 1.0 / p);
        }
        if flags2 & 1 != 0 {
            let n = h(0xC6) as i16 as i32;
            src.set_i(off::NUM_PERIODS, n);
            src.set_byte(off::FREEZABLE, (n == -1) as u8);
        }
        if flags & 0x10000 != 0 {
            src.set_i(off::NUMBER, rec[0xE] as i32);
        }
        if flags & 0x20000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).accel[..3].copy_from_slice(&[f(0x84), f(0x88), f(0x8C)]);
        }
        if flags & 0x40000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).friction = f(0x90);
        }
        if flags & 0x80000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).wind_factor = f(0x94);
        }
        let src = &mut self.sources[s];
        for (bit, at, from) in [(0x100000, off::RADIUS, 0x9C), (0x200000, off::INITIAL_AGE, 0xA4), (0x400000, off::LIFESPAN, 0xAC)] {
            if flags & bit != 0 {
                src.set_f(at, f(from));
                src.set_f(at + 4, f(from + 4));
            }
        }
        if flags & 0x800000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).set_near_fade(f(0xB4) * f(0xB4), f(0xB8) * f(0xB8));
        }
        if flags & 0x1000000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).set_far_fade(f(0xBC) * f(0xBC), f(0xC0) * f(0xC0));
        }
        let src = &mut self.sources[s];
        if flags2 & 0x100000 != 0 {
            src.set_i(off::TINT, h(0xD2) as i16 as i32);
        }
        if flags2 & 0x1000 != 0 {
            let d = f(0xD8);
            src.set_f(off::DISTANCE, d * d);
        }
        if flags2 & 0x2000 != 0 {
            src.set_byte(off::LANDMARK, (flags2 & 0x4000 != 0) as u8);
        }
        if flags2 & 0x8000 != 0 {
            src.set_byte(off::DO_AGE_LOD, (flags2 & 0x10000 != 0) as u8);
        }
        if flags2 & 0x20000 != 0 {
            src.set_byte(off::DO_SPAWN_LOD, (flags2 & 0x40000 != 0) as u8);
        }
        if flags & 0x4000_0000 != 0 {
            return Err("PARTICLE_SOURCE's bounding box (SetHasBBox) is not modelled".into());
        }
        if flags & 0x2000000 != 0 {
            let p = self.branch(s);
            self.prop_mut(p).priority = f(0x98);
        }
        if flags & 0x4000000 != 0 || flags & 0x8000000 != 0 {
            let base = h(0xC8) as usize;
            let n = rec[0x10] as usize;
            if flags & 0x4000000 != 0 {
                self.sources[s].textures.clear();
            } else {
                let p = self.branch(s);
                self.prop_mut(p).tex_seq.clear();
            }
            for i in 0..n {
                let k = base + 8 * i;
                let name = i16::from_le_bytes([rec[k], rec[k + 1]]) as usize;
                let fr = f(k + 4);
                if let Some(t) = texture(name) {
                    if !self.dyn_tex.contains(&t) {
                        self.dyn_tex.push(t.clone());
                    }
                    if flags & 0x4000000 != 0 {
                        self.sources[s].textures.push(t);
                    } else {
                        let p = self.branch(s);
                        self.prop_mut(p).tex_seq.push((fr, t));
                    }
                }
            }
        }
        if flags & 0x1000_0000 != 0 {
            let base = h(0xCA) as usize;
            let n = rec[0x11] as usize;
            let p = self.branch(s);
            self.prop_mut(p).color_seq.clear();
            for i in 0..n {
                let k = base + 20 * i;
                let p = self.branch(s);
                self.prop_mut(p).color_seq.push((f(k), [f(k + 4), f(k + 8), f(k + 12), f(k + 16)]));
            }
        }
        if flags & 0x8000_0000 != 0 {
            let m = model(rec[0xF] as usize);
            let p = self.branch(s);
            self.prop_mut(p).model = m;
            let src = &mut self.sources[s];
            for k in 0..3 {
                src.set_f(off::ROTATION + 8 * k, f(0x68 + 8 * k));
                src.set_f(off::ROTATION + 8 * k + 4, f(0x6C + 8 * k));
            }
        }
        if flags & 0x2000_0000 != 0 {
            let base = h(0xCC) as usize;
            let n = rec[0x12] as usize;
            let p = self.branch(s);
            self.prop_mut(p).scale_seq.clear();
            for i in 0..n {
                let k = base + 8 * i;
                let p = self.branch(s);
                self.prop_mut(p).scale_seq.push((f(k), f(k + 4)));
            }
        }
        Ok(())
    }
}
