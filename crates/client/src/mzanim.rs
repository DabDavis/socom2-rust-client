//! The mission's ZAnim (lane M9): `ui::exec`'s interpreter over the mission's sets -- the map's
//! `MZANIM.ZAR` ("mission") and `RUN/CZANIM.ZAR` ("common"), loaded and started as
//! `CMission::ZAnimLoad` / `CMission::Start` do -- on the world's nodes ([`MHost`]: the world tree,
//! its models, the anims' instances), run each frame with the scheduler's dT and held to the port's
//! `[fe] C` record (`PLAT_ZANIM_TRACE=4`) line for line.
//!
//! What this side does not run yet is the record's, and counted as such ([`Stats::fed`]): a command
//! type no handler here models (the AI's command set -- GOTO, ANIMATE, HOLD, INREGION ...; the
//! HUD's, the camera's) takes its result from the record's line for the same anim, sequence,
//! offset and type (and, where the record has its `[fe] R` line, the dT it left and the record's
//! bytes as the tick wrote them); an anim the game's code activates (not a script's
//! CALL_ANIMATION: LoadLensFx, the SEALs' ripples, the camera's lens effects) is activated when the
//! record first ticks it; a valve the game's code sets is set where the record's `[fe] v` lines
//! show it (records made before those lines: never). A line that differs in anim, sequence,
//! offset or type is a divergence: the run stops there and says so.
//!
//! Computed: the core commands (`ui::exec`), and here IRIS_EFFECT ([`PipeEffect`]: the pipe's
//! post effect, whose tick [`PipeEffect::tick`] is CPipeEffect::Tick).

use std::collections::BTreeMap;

use gamez::node::Node;
use ui::exec::{self, Host, NodeId, Zanim};

/// Where a node of the host's table is.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// In the world's tree: the child indices from the world's root (empty: the world).
    World(Vec<usize>),
    /// A model of the assets (`CWorld::GetModel`): its library and index.
    Model((usize, usize)),
    /// An anim's instance not (yet) in the world: the loose node `k`, then the path below it.
    Loose(usize, Vec<usize>),
    /// A node of the game's this side has no tree for (the camera): its name.
    Named(Vec<u8>),
}

/// The host's node table and the instances it made.
#[derive(Clone, Debug, Default)]
pub struct Nodes {
    pub places: Vec<Place>,
    pub loose: Vec<Option<Node>>,
    /// World children this side added (an instance's root: the viewer gives each its grid cells).
    pub added: Vec<usize>,
    /// The nodes the game's code places each frame and this side does not (`Named`): their
    /// matrices, fed.
    pub named: BTreeMap<Vec<u8>, [f32; 16]>,
}

impl Nodes {
    fn id(&mut self, p: Place) -> NodeId {
        if let Some(i) = self.places.iter().position(|q| *q == p) {
            return i;
        }
        self.places.push(p);
        self.places.len() - 1
    }
}

/// `CNode::FindChild(name, true)`: among the children, then below each in turn.
fn find_child(n: &Node, name: &[u8], path: &mut Vec<usize>) -> bool {
    if let Some(i) = n.children.iter().position(|c| c.name == name) {
        path.push(i);
        return true;
    }
    for (i, c) in n.children.iter().enumerate() {
        path.push(i);
        if find_child(c, name, path) {
            return true;
        }
        path.pop();
    }
    false
}

fn at<'n>(mut n: &'n Node, path: &[usize]) -> Option<&'n Node> {
    for &i in path {
        n = n.children.get(i)?;
    }
    Some(n)
}

fn at_mut<'n>(mut n: &'n mut Node, path: &[usize]) -> Option<&'n mut Node> {
    for &i in path {
        n = n.children.get_mut(i)?;
    }
    Some(n)
}

/// A row-major 4x4 product (a * b), the translation in the last row.
fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            o[r * 4 + c] = a[r * 4] * b[c] + a[r * 4 + 1] * b[4 + c] + a[r * 4 + 2] * b[8 + c] + a[r * 4 + 3] * b[12 + c];
        }
    }
    o
}

/// One line of the record's ZAnim trace (`[fe] C`), with its `[fe] R` when the record has them.
#[derive(Clone, Debug, PartialEq)]
pub struct RecLine {
    pub anim: String,
    pub seq: usize,
    pub pc: usize,
    pub ty: u16,
    pub done: bool,
    /// The record's task (`[fe] T`, by its index in the walk) the line ran in, when it has them.
    pub task: Option<usize>,
    /// `[fe] R`: the dT given and left, the sequence's header words, the record's words.
    pub r: Option<(f32, f32, [u32; 7], Vec<u32>)>,
}

impl RecLine {
    pub fn key(&self) -> String {
        format!("{} {} {} {:x} {}", self.anim, self.seq, self.pc, self.ty, self.done as u8)
    }
}

/// One scheduler walk of the record: its lines, the tasks it ticked (`[fe] T`), the valves
/// the game set before each task (`[fe] v`), and the world frame it preceded.
#[derive(Clone, Debug, Default)]
pub struct RecFrame {
    /// `[ms] Wt <n>`: zVid.frameNumber of the RenderWorld after the walk.
    pub frame: u32,
    /// The walk's dT: the `[fe] T` lines', else `[ms] Wt`'s.
    pub dt: f32,
    /// `[ms] Wt`'s dT (the ripples ticked: the mission not paused).
    pub wt: Option<f32>,
    /// Whether the scheduler walked the anims before this frame (a paused frame's did not).
    pub walked: bool,
    pub lines: Vec<RecLine>,
    /// `[fe] T`: each task's anim, dT and paused flag, in the walk's order; for each, the `[fe] v`
    /// lines before it.
    pub tasks: Vec<(String, f32, bool, Vec<(String, i32)>)>,
    /// Each `[fe] T`'s anim state (2: activated since the last walk, its ActivateBegin pending).
    pub task_state: Vec<u8>,
    /// `[fe] v` lines after the walk's last task (before the next walk's first).
    pub valves_after: Vec<(String, i32)>,
    /// `[ms] I` (lane M8): the world's ZAnim instances before RenderWorld: per node (depth, name,
    /// active, opacity bits, matrix bits).
    pub zinst: Vec<(usize, String, bool, u32, [u32; 16])>,
    /// `[ms] Ep` (lane M9): the ring, the frame time, the effect's words before and after its tick.
    pub ep: Option<EpLine>,
    /// `[ms] E` (lane M4): the pipe's words 0x6D0.. (the effect's colour: mode, rgba, the ALPHA
    /// word's halves) and the brightness ring (index, 16 floats).
    pub e: Option<([u32; 4], i32, [f32; 16])>,
    /// `[pt] M` (lane M9): each Particle::Source::Tick of the frame's CCoreState tick (after the
    /// walk and RenderWorld): the source's pointer, the rand draws before and after, its 78 words
    /// before the tick.
    pub pt: Vec<(u32, u64, Option<u64>, Vec<u32>)>,
}

/// `[ms] Ep`.
#[derive(Clone, Debug, PartialEq)]
pub struct EpLine {
    pub frame: u32,
    pub frame_time: f32,
    pub ring_index: i32,
    pub ring: [f32; 16],
    pub before: [u32; 22],
    pub after: [u32; 22],
}

fn hexw(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}

fn hexf(s: &str) -> Option<f32> {
    // `%a`: [-]0x1.hhhp[+-]d, or 0x0p+0
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let s = s.strip_prefix("0x")?;
    let (m, e) = s.split_once('p')?;
    let e: i32 = e.parse().ok()?;
    let (ip, fp) = m.split_once('.').unwrap_or((m, ""));
    let mut v = u64::from_str_radix(ip, 16).ok()? as f64;
    let mut scale = 1.0 / 16.0;
    for c in fp.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    let v = v * 2f64.powi(e);
    Some(if neg { -v } else { v } as f32)
}

/// The record's mission walks out of a run.log: from the first `[fe] C` line of an anim in
/// `anims` (the mission's and common sets') on, each closed by its `[ms] Wt` line. Lines of
/// anims outside `anims` (the front end's, the HUD's menus) are left out.
pub fn read_record(path: &std::path::Path, anims: &std::collections::HashSet<String>) -> std::io::Result<Vec<RecFrame>> {
    use std::io::BufRead;
    let f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    let mut out = vec![];
    let mut cur = RecFrame::default();
    let mut started = false;
    let mut pending_v: Vec<(String, i32)> = vec![];
    let mut keep_r = false;
    let mut has_t = false;
    let mut buf = vec![];
    let mut rd = f;
    loop {
        buf.clear();
        if rd.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let Ok(l) = std::str::from_utf8(&buf) else { continue };
        let l = l.trim_end();
        if let Some(r) = l.strip_prefix("[fe] C ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 6 {
                continue;
            }
            if !anims.contains(w[0]) {
                keep_r = false;
                continue;
            }
            started = true;
            keep_r = true;
            cur.lines.push(RecLine {
                anim: w[0].to_string(),
                seq: w[1].parse().unwrap_or(0),
                pc: w[2].parse().unwrap_or(0),
                ty: u16::from_str_radix(w[3], 16).unwrap_or(0),
                done: w[5] == "1",
                task: cur.tasks.len().checked_sub(1),
                r: None,
            });
        } else if let Some(r) = l.strip_prefix("[fe] R ") {
            if !keep_r || !started {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 9 {
                continue;
            }
            let mut hdr = [0u32; 7];
            for (k, h) in hdr.iter_mut().enumerate() {
                *h = hexw(w[2 + k]).unwrap_or(0);
            }
            let rec: Vec<u32> = b.split(' ').filter_map(hexw).collect();
            if let Some(last) = cur.lines.last_mut() {
                last.r = Some((hexf(w[0]).unwrap_or(0.0), hexf(w[1]).unwrap_or(0.0), hdr, rec));
            }
        } else if let Some(r) = l.strip_prefix("[fe] T ") {
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 2 || !anims.contains(w[0]) {
                // another set's task: its valves stay pending for the next mission task
                continue;
            }
            started = true;
            let dt = hexf(w[1]).unwrap_or(0.0);
            let paused = w.get(3).is_some_and(|p| *p == "1");
            cur.tasks.push((w[0].to_string(), dt, paused, std::mem::take(&mut pending_v)));
            cur.task_state.push(w.get(2).and_then(|x| x.parse().ok()).unwrap_or(0));
        } else if let Some(r) = l.strip_prefix("[fe] v ") {
            if let Some((n, v)) = r.rsplit_once(' ') {
                pending_v.push((n.to_string(), v.parse().unwrap_or(0)));
            }
        } else if let Some(r) = l.strip_prefix("[ms] Wt ") {
            // the ripples' tick: the mission ran this frame (not paused); its dT
            let w: Vec<&str> = r.split(' ').collect();
            cur.wt = hexw(w.get(1).copied().unwrap_or("0")).map(f32::from_bits);
        } else if let Some(r) = l.strip_prefix("[ms] W ") {
            // the world frame closes the walk before it (a paused frame -- no [ms] Wt -- had
            // none, unless the record's [fe] T lines say otherwise)
            if !started {
                continue;
            }
            cur.frame = r.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
            has_t |= !cur.tasks.is_empty();
            cur.walked = if has_t { !cur.tasks.is_empty() } else { cur.wt.is_some() };
            cur.dt = cur.tasks.first().map_or(cur.wt.unwrap_or(0.0), |t| t.1);
            cur.valves_after = std::mem::take(&mut pending_v);
            out.push(std::mem::take(&mut cur));
        } else if let Some(r) = l.strip_prefix("[ms] I ") {
            if !started || out.is_empty() {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            if w.len() < 24 {
                continue;
            }
            let m: [u32; 16] = std::array::from_fn(|k| hexw(w[8 + k]).unwrap_or(0));
            out.last_mut().unwrap().zinst.push((
                w[0].parse().unwrap_or(0),
                w[3].to_string(),
                w[4] == "1",
                hexw(w[5]).unwrap_or(0),
                m,
            ));
        } else if let Some(r) = l.strip_prefix("[pt] M ") {
            if !started || out.is_empty() {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 3 + 78 {
                continue;
            }
            let after = (b != "-").then(|| b.split(' ').next().and_then(|x| u64::from_str_radix(x, 16).ok())).flatten();
            out.last_mut().unwrap().pt.push((
                hexw(w[0]).unwrap_or(0),
                u64::from_str_radix(w[1], 16).unwrap_or(0),
                after,
                w[3..3 + 78].iter().filter_map(|x| hexw(x)).collect(),
            ));
        } else if let Some(r) = l.strip_prefix("[ms] Ep ") {
            if !started {
                continue;
            }
            let (a, b) = r.split_once(" | ").unwrap_or((r, ""));
            let w: Vec<&str> = a.split(' ').collect();
            if w.len() < 3 + 16 + 22 {
                continue;
            }
            let ring: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[3 + k]).unwrap_or(0)));
            let before: [u32; 22] = std::array::from_fn(|k| hexw(w[19 + k]).unwrap_or(0));
            let bw: Vec<u32> = b.split(' ').filter_map(hexw).collect();
            let after: [u32; 22] = std::array::from_fn(|k| bw.get(k).copied().unwrap_or(0));
            // the tick runs in CCoreState::Tick after the world's frame: the walk just closed
            let line = EpLine {
                frame: w[0].parse().unwrap_or(0),
                frame_time: f32::from_bits(hexw(w[1]).unwrap_or(0)),
                ring_index: w[2].parse().unwrap_or(0),
                ring,
                before,
                after,
            };
            if let Some(f) = out.last_mut() {
                f.ep = Some(line);
            }
        } else if let Some(r) = l.strip_prefix("[ms] E ") {
            if !started {
                continue;
            }
            let w: Vec<&str> = r.split(' ').collect();
            let Some(b) = w.iter().position(|x| *x == "B") else { continue };
            if w.len() < b + 18 || b < 6 {
                continue;
            }
            let col: [u32; 4] = std::array::from_fn(|k| hexw(w[2 + k]).unwrap_or(0));
            let ring: [f32; 16] = std::array::from_fn(|k| f32::from_bits(hexw(w[b + 2 + k]).unwrap_or(0)));
            if let Some(f) = out.last_mut() {
                f.e = Some((col, w[b + 1].parse().unwrap_or(0), ring));
            }
        }
    }
    Ok(out)
}

/// The valves as the front end's frames left them (`[fe] V`: each change at a menu frame's end,
/// a new valve's first value), in their first appearance's order -- what CValve::m_list holds when
/// the mission's sets load (the load's own changes, made outside a menu frame, are not in them).
pub fn read_fe_valves(path: &std::path::Path) -> std::io::Result<Vec<(String, i32)>> {
    use std::io::BufRead;
    let mut rd = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    let mut out: Vec<(String, i32)> = vec![];
    let mut buf = vec![];
    loop {
        buf.clear();
        if rd.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let Ok(l) = std::str::from_utf8(&buf) else { continue };
        if l.starts_with("[ms] W ") {
            break;
        }
        if let Some(r) = l.trim_end().strip_prefix("[fe] V ") {
            if let Some((n, v)) = r.rsplit_once(' ') {
                let v = v.parse().unwrap_or(0);
                match out.iter_mut().find(|x| x.0 == n) {
                    Some(x) => x.1 = v,
                    None => out.push((n.to_string(), v)),
                }
            }
        }
    }
    Ok(out)
}

/// The pipe's post effect (`CPipeEffect`, thePipe+0x688; zrndr_postfx.cpp), which IRIS_EFFECT
/// sets (`IrisEffect`'s view of it) and CCoreState::Tick ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct PipeEffect {
    pub mode: u32,
    pub m_4: f32,
    pub m_8: f32,
    pub m_c: f32,
    pub m_10: f32,
    pub color: u32,
    pub m_18: f32,
    pub m_1c: f32,
    pub m_20: i32,
    pub m_24: u8,
    pub reg: u64,
    pub on: bool,
    pub m_32: u8,
    pub m_34: f32,
    /// Tick's statics: the last three m_34 and where the next goes.
    pub hist: [f32; 3],
    pub idx: usize,
    /// The colour the tick leaves at thePipe+0x6D0: mode, rgba, the register word's halves.
    pub out: [u32; 4],
}

impl Default for PipeEffect {
    /// `CPipeEffect()`.
    fn default() -> Self {
        PipeEffect {
            mode: 2,
            m_4: 0.35,
            m_8: 0.0,
            m_c: 100.0,
            m_10: 0.0,
            m_20: 16,
            m_18: -5.0,
            m_1c: -0.6666667,
            color: 0x80808080,
            m_34: 0.0,
            on: false,
            m_24: 0,
            m_32: 0,
            reg: 0x80_0000_0069,
            hist: [0.0; 3],
            idx: 0,
            out: [0; 4],
        }
    }
}

/// `func_0033D1E0`: v eased toward target by exp(rate * dt).
fn ease(v: f32, target: f32, rate: f32, dt: f32) -> f32 {
    target + (v - target) * (rate * dt).exp()
}

impl PipeEffect {
    /// The effect's 0x58 bytes as words (`[ms] Ep`'s layout), the parts this model keeps.
    pub fn words(&self) -> [u32; 22] {
        let mut w = [0u32; 22];
        w[0] = self.mode;
        w[1] = self.m_4.to_bits();
        w[2] = self.m_8.to_bits();
        w[3] = self.m_c.to_bits();
        w[4] = self.m_10.to_bits();
        w[5] = self.color;
        w[6] = self.m_18.to_bits();
        w[7] = self.m_1c.to_bits();
        w[8] = self.m_20 as u32;
        w[9] = self.m_24 as u32;
        w[10] = self.reg as u32;
        w[11] = (self.reg >> 32) as u32;
        w[12] = self.on as u32 * 0x100 | (self.m_32 as u32) << 16;
        w[13] = self.m_34.to_bits();
        w
    }

    /// Words `[ms] Ep` and [`words`] both carry, compared (the byte at 0x24 and 0x30-0x32 masked to
    /// what is set; 0x38 on: padding and SOCOM II's unused words).
    pub fn differs(&self, w: &[u32; 22]) -> Vec<usize> {
        let mine = self.words();
        let mask = |k: usize| match k {
            9 => 0xFF,
            12 => 0xFFFF00,
            _ => 0xFFFF_FFFF,
        };
        (0..14).filter(|&k| mine[k] & mask(k) != w[k] & mask(k)).collect()
    }

    /// `func_00264610`, IRIS_EFFECT: the fields its flags name; the blend by its selectors and
    /// alpha (0x8000; an expression, 0x10000, refused); done after its time.
    pub fn iris_command(&mut self, rec: &[u8], cmd_timer: f32, dt: &mut f32) -> Result<bool, String> {
        let w = |o: usize| u32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        let f = |o: usize| f32::from_bits(w(o));
        let flags = w(4) & 0xFF_FFFF;
        let i20 = (w(4) >> 24) as i32;
        let mode = rec[8];
        let sel = rec[9];
        if flags & 1 != 0 {
            // SetOn (and data_004A4548's mirror)
            self.on = flags & 2 != 0;
        }
        if flags & 4 != 0 {
            self.m_20 = i20;
        }
        if flags & 8 != 0 {
            self.m_4 = f(0xC);
        }
        if flags & 0x10 != 0 {
            self.m_8 = f(0x10);
        }
        if flags & 0x20 != 0 {
            self.mode = mode as u32;
        }
        if flags & 0x40 != 0 {
            self.color = w(0x28);
        }
        if flags & 0x80 != 0 {
            self.m_c = f(0x14);
        }
        if flags & 0x100 != 0 {
            self.m_10 = f(0x18);
        }
        if flags & 0x200 != 0 {
            self.m_18 = -1.0 / f(0x1C);
        }
        if flags & 0x400 != 0 {
            self.m_1c = -1.0 / f(0x20);
        }
        if flags & 0x800 != 0 {
            self.m_32 = (flags & 0x1000 != 0) as u8;
        }
        if flags & 0x2000 != 0 {
            self.m_24 = (flags & 0x4000 != 0) as u8;
        }
        if flags & 0x8000 != 0 {
            let fix = ((128.0 * f(0x24)) as i32).clamp(0, 255) as u64;
            // GsAlpha: A 0-1, B 2-3, C 4-5, D 6-7, FIX 32-39, from the record's selector byte
            let (a, b, c, d) = (sel & 3, sel >> 2 & 3, sel >> 4 & 3, sel >> 6 & 3);
            self.reg = (a as u64) | (b as u64) << 2 | (c as u64) << 4 | (d as u64) << 6 | fix << 32;
        }
        if flags & 0x10000 != 0 {
            return Err("IRIS_EFFECT with an alpha expression (zAnimAlphaExpr)".into());
        }
        let time = f(0x30);
        let mut done = true;
        if !(time <= 0.0) {
            if !(*dt + cmd_timer <= time) {
                *dt -= time - cmd_timer;
            } else {
                done = false;
                *dt = 0.0;
            }
        }
        Ok(done)
    }

    /// `CPipeEffect::Tick`: the level the ring gives (func_003B1BF0(m_20)), m_34 eased toward the
    /// target and averaged over three frames, the alpha into the register word's high half.
    /// `None` where the tick reads `target` uninitialised (the level at or past m_4 with m_24
    /// clear: the stack's word, in both builds).
    pub fn tick(&mut self, ring: &[f32; 16], ring_index: i32, frame_time: f32) -> Option<()> {
        self.tick_with(ring, ring_index, frame_time, None, None)
    }

    /// [`tick`], where the target is unset: `unset` the value taken for it (`None`: refused), or
    /// `fed` m_34 as the record's tick left it (the rest of the tick then computed from it).
    pub fn tick_with(&mut self, ring: &[f32; 16], ring_index: i32, frame_time: f32, unset: Option<f32>, fed: Option<f32>) -> Option<()> {
        if !self.on {
            self.out[0] = 0;
            return Some(());
        }
        let level = brightness(ring, ring_index, self.m_20 as u32);
        let target = if self.m_24 != 0 && !(level <= self.m_4) {
            Some((level - self.m_4) / (self.m_8 - level))
        } else if level < self.m_4 {
            Some((self.m_4 - level) / (self.m_4 - self.m_8))
        } else {
            unset
        };
        match (target, fed) {
            (Some(target), _) => {
                if self.m_34 < target {
                    self.m_34 = ease(self.m_34, target, self.m_1c, frame_time);
                } else if !(self.m_34 <= target) {
                    self.m_34 = ease(self.m_34, target, self.m_18, frame_time);
                }
            }
            (None, Some(v)) => self.m_34 = v,
            (None, None) => return None,
        }
        self.hist[self.idx] = self.m_34;
        self.idx += 1;
        if self.idx >= 3 {
            self.idx = 0;
        }
        let mut avg = 0.0f32;
        for h in self.hist {
            avg += h;
        }
        avg /= 3.0;
        let mut a: f32 = if !(self.m_10 <= 0.0) {
            let k = (0.785_398_2f32).cos() - 0.5;
            let t = std::f32::consts::PI * (1.0 - avg);
            let w = k * ((self.m_10 - 1.0) * (2.0 * t).sin());
            let c = 0.5 * (1.0 + (t.cos() - w));
            (0.5 + c * self.m_c) as i32 as f32
        } else {
            (0.5 + avg * self.m_c) as i32 as f32
        };
        if 255.0 < a {
            a = 255.0;
        }
        self.out = [self.mode, self.color, self.reg as u32, a as u32];
        if target.is_none() { None } else { Some(()) }
    }
}

/// `func_003B1BF0(n)`: the mean of the ring -- all sixteen, or n back from the newest.
pub fn brightness(ring: &[f32; 16], index: i32, n: u32) -> f32 {
    let mut sum = 0.0f32;
    if n == 16 {
        for x in ring {
            sum += x;
        }
        sum / 16.0
    } else {
        let mut idx = index as u32;
        for _ in 0..n {
            sum += ring[(idx & 15) as usize];
            idx = idx.wrapping_sub(1);
        }
        sum / n as f32
    }
}

/// A particle source's settings as `Particle::Source`'s 0x138 bytes (words), as the defaults
/// (`func_0032AB20` and the constructor) and PARTICLE_SOURCE (`zAnimParticleSourceTick`) set them;
/// what the source's properties object takes (accel, friction, wind, fades, priority, the
/// sequences, the model) is not in these words. `unknown` marks words this side cannot set: a
/// point through a node it has no matrix for, a rand draw, the camera's far plane.
#[derive(Clone, Debug)]
pub struct PSource {
    pub w: [u32; 78],
    pub unknown: Vec<usize>,
    pub active: bool,
}

/// The words a source's settings occupy (byte offsets / 4): compared with the record's.
pub const PSOURCE_WORDS: [usize; 50] = [
    0x10 / 4, 0x14 / 4, 0x18 / 4, 0x1C / 4, 0x20 / 4, 0x24 / 4, 0x28 / 4, 0x2C / 4, 0x30 / 4, 0x34 / 4, 0x38 / 4, 0x3C / 4,
    0x48 / 4, 0x4C / 4, 0x54 / 4, 0x58 / 4, 0x5C / 4, 0x60 / 4, 0x64 / 4, 0x68 / 4, 0x6C / 4, 0x70 / 4, 0x74 / 4, 0x78 / 4,
    0x7C / 4, 0x80 / 4, 0x84 / 4, 0x88 / 4, 0x8C / 4, 0x90 / 4, 0x94 / 4, 0x98 / 4, 0x9C / 4, 0xA0 / 4, 0xA4 / 4, 0xA8 / 4,
    0xAC / 4, 0xB0 / 4, 0xB4 / 4, 0xB8 / 4, 0xBC / 4, 0xC0 / 4, 0xC4 / 4, 0xC8 / 4, 0xCC / 4, 0xD0 / 4, 0xD4 / 4, 0xD8 / 4,
    0x40 / 4, 0x1C / 4,
];

impl PSource {
    /// `func_0032A800` / `func_0032AB20`: the defaults (the ranges the .data's 0 and 1: perturb
    /// 0..0, radius, life and age 1? -- read off the record's first source instead: `ranges`).
    pub fn new() -> PSource {
        let mut w = [0u32; 78];
        let f = |x: f32| x.to_bits();
        w[0x24 / 4] = f(1.0); // m_streakLen
        w[0x28 / 4] = f(0.3); // m_streakFade
        w[0x1C / 4] = f(1.0); // m_period
        w[0x20 / 4] = f(1.0); // m_invPeriod
        w[0x40 / 4] = -1i32 as u32; // m_numPeriods
        w[0x48 / 4] = 1; // m_number
        // 0x14: _14[0..3] = 1, m_freezable (0x17) = 1; 0x18: m_landmark 0, m_doAgeLOD 1,
        // m_doSpawnLOD 1, m_distInterval 0
        w[0x14 / 4] = 0x0101_0101;
        w[0x18 / 4] = 0x0001_0100;
        // m_distance (the camera's far plane squared) and the ranges (the .data's eighteen
        // floats): unknown until a command sets them
        let mut unknown = vec![0x4C / 4];
        unknown.extend((0x60 / 4..0x90 / 4).chain(0xAC / 4..0xDC / 4));
        // the rotation ranges: the defaults leave them as the heap had them (set for ROTATED
        // only, the one type that reads them)
        unknown.extend(0x2C / 4..0x3C / 4);
        PSource { w, unknown, active: false }
    }

    fn setb(&mut self, off: usize, v: u8) {
        let k = off / 4;
        let sh = (off % 4) * 8;
        self.w[k] = self.w[k] & !(0xFF << sh) | (v as u32) << sh;
    }

    fn setf(&mut self, off: usize, v: f32) {
        self.w[off / 4] = v.to_bits();
        self.unknown.retain(|&k| k != off / 4);
    }

    fn unknown_at(&mut self, off: usize) {
        if !self.unknown.contains(&(off / 4)) {
            self.unknown.push(off / 4);
        }
    }

    /// `zAnimParticleSourceTick` on the source words (`rec`: the command's record; `arg_pnt` the
    /// anim's point argument of a type; `node_world` the command's node's place, when known).
    pub fn command(&mut self, rec: &[u8], arg_pnt: &dyn Fn(u8) -> Option<[f32; 3]>, node_world: Option<[f32; 3]>) {
        let w = |o: usize| u32::from_le_bytes(rec[o..o + 4].try_into().unwrap());
        let h = |o: usize| u16::from_le_bytes([rec[o], rec[o + 1]]);
        let f = |o: usize| f32::from_bits(w(o));
        let (flags, flags2) = (w(4), w(8));
        let ty = rec[0x13] & 0xF;
        if flags & 1 != 0 {
            let on = flags & 2 != 0;
            if self.active != on {
                self.active = on;
            }
        }
        if ty != 4 {
            self.setb(0x3C, ty);
            if ty == 3 {
                let o = h(0xD0) as usize;
                if o > 0 {
                    self.setf(0x24, f(o));
                    self.setf(0x28, f(o + 4));
                }
            } else if ty == 1 {
                let o = h(0xCE) as usize;
                let v = if o > 0 { [f(o), f(o + 4), f(o + 8), f(o + 12)] } else { [0.0; 4] };
                for (k, x) in v.iter().enumerate() {
                    self.setf(0x2C + 4 * k, *x);
                }
            }
        }
        let mut pos = [0.0f32; 3];
        let mut moved = false;
        let mut unknown_pos = false;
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
        if flags & 0x20 != 0 {
            match node_world {
                Some(p) => pos = [pos[0] + p[0], pos[1] + p[1], pos[2] + p[2]],
                None => unknown_pos = true,
            }
            moved = true;
        }
        if moved && flags2 & 8 != 0 && h(0xC4) > 0 {
            unknown_pos = true; // the position's rand draws
        }
        if moved {
            for k in 0..3 {
                if unknown_pos {
                    self.unknown_at(0x54 + 4 * k);
                } else {
                    self.setf(0x54 + 4 * k, pos[k]);
                }
            }
        }
        let scale = |v: [f32; 3], s: f32| [v[0] * s, v[1] * s, v[2] * s];
        if flags2 & (2 | 0x40 | 0x100) != 0 {
            // a velocity from the call's arguments (a velocity, a direction, a plane)
            let v = if flags2 & 2 != 0 { arg_pnt(7).map(|a| scale(a, f(0x20))) } else { None };
            for k in 0..3 {
                match v {
                    Some(v) => self.setf(0x90 + 4 * k, v[k]),
                    None => self.unknown_at(0x90 + 4 * k),
                }
            }
        } else if flags & 0x40 != 0 {
            for k in 0..3 {
                self.setf(0x90 + 4 * k, f(0x20 + 4 * k));
            }
        }
        if flags2 & 0x284 != 0 {
            if flags2 & 4 != 0 {
                if let Some(a) = arg_pnt(7) {
                    let v = scale(a, f(0x2C));
                    for k in 0..3 {
                        self.setf(0x9C + 4 * k, v[k]);
                    }
                }
            } else {
                for k in 0..3 {
                    self.unknown_at(0x9C + 4 * k);
                }
            }
        } else if flags & 0x80 != 0 {
            for k in 0..3 {
                self.setf(0x9C + 4 * k, f(0x2C + 4 * k));
            }
        }
        if flags2 & 0x10 != 0 {
            self.setb(0xA8, (flags2 & 0x20 != 0) as u8);
        }
        if flags2 & 0x80000 != 0 {
            self.setb(0xA9, 1);
        }
        let ranges = [
            (0x100, 0xAC, 0x38),
            (0x200, 0xB4, 0x40),
            (0x400, 0xBC, 0x48),
            (0x800, 0x60, 0x50),
            (0x1000, 0x68, 0x58),
            (0x2000, 0x70, 0x60),
            (0x100000, 0xC4, 0x9C),
            (0x200000, 0xD4, 0xA4),
            (0x400000, 0xCC, 0xAC),
        ];
        for (bit, at, from) in ranges {
            if flags & bit != 0 {
                self.setf(at, f(from));
                self.setf(at + 4, f(from + 4));
            }
        }
        if flags & 0x4000 != 0 || flags & 0x8000 != 0 {
            self.setb(0x1B, (flags & 0x4000 != 0) as u8);
            let p = f(0x80);
            self.setf(0x1C, p);
            self.setf(0x20, 1.0 / p);
        }
        if flags2 & 1 != 0 {
            let n = h(0xC6) as i16 as i32;
            self.w[0x40 / 4] = n as u32;
            self.setb(0x17, (n == -1) as u8);
        }
        if flags & 0x10000 != 0 {
            self.w[0x48 / 4] = rec[0xE] as u32;
        }
        if flags2 & 0x100000 != 0 {
            self.w[0x10 / 4] = h(0xD2) as i16 as i32 as u32;
        }
        if flags2 & 0x1000 != 0 {
            let d = f(0xD8);
            self.setf(0x4C, d * d);
        }
        if flags2 & 0x2000 != 0 {
            self.setb(0x18, (flags2 & 0x4000 != 0) as u8);
        }
        if flags2 & 0x8000 != 0 {
            self.setb(0x19, (flags2 & 0x10000 != 0) as u8);
        }
        if flags2 & 0x20000 != 0 {
            self.setb(0x1A, (flags2 & 0x40000 != 0) as u8);
        }
        if flags & 0x8000_0000 != 0 {
            for (k, at) in [0x78usize, 0x80, 0x88].iter().enumerate() {
                self.setf(*at, f(0x68 + 8 * k));
                self.setf(at + 4, f(0x6C + 8 * k));
            }
        }
    }

    /// The settings words that differ from a record's source words (unknown ones skipped; the
    /// period count 0x40 is the tick's too: compared only on a source's first tick).
    pub fn differs(&self, rec: &[u32], first: bool) -> Vec<usize> {
        let mut out = vec![];
        for &k in PSOURCE_WORDS.iter().take(48) {
            if self.unknown.contains(&k) || rec.get(k).is_none() {
                continue;
            }
            // the draw type's byte and 0xA8's two flags (the rest padding: the heap's)
            let mask = match k * 4 {
                0x3C => 0xFF,
                0xA8 => 0xFFFF,
                _ => 0xFFFF_FFFF,
            };
            if self.w[k] & mask != rec[k] & mask {
                out.push(k * 4);
            }
        }
        if first && self.w[0x10] != rec[0x10] {
            out.push(0x40);
        }
        out
    }
}

impl Default for PSource {
    fn default() -> Self {
        PSource::new()
    }
}

/// What the record gave and this side computed.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Commands run here and found equal to the record's line.
    pub computed: usize,
    /// Commands whose result was the record's (by type name).
    pub fed: BTreeMap<String, usize>,
    /// Anims activated as the record first ticks them (the game's code's activations).
    pub activated: BTreeMap<String, usize>,
    /// Anims the game's code stopped (by name).
    pub stopped: BTreeMap<String, usize>,
    /// Sequences the game's code started (by anim and index).
    pub seqs_fed: BTreeMap<String, usize>,
    /// Anims paused or resumed as the record's `[fe] T` has them (the game's code: an AI's).
    pub paused_fed: BTreeMap<String, usize>,
    /// Valves set from the record's `[fe] v` (by name).
    pub valves_fed: BTreeMap<String, usize>,
    /// Lines in the frames run, and those equal in the walk's own order.
    pub lines: usize,
    pub in_order: usize,
}

/// The host: the world's tree and models, the instances, the record's frame for the fed results.
pub struct MHost<'a> {
    pub tree: &'a mut Node,
    pub assets: &'a mut gamez::world::Assets,
    pub nodes: &'a mut Nodes,
    pub effect: &'a mut PipeEffect,
    pub rec: &'a RecFrame,
    /// Per anim name: how many of its record lines this walk has used.
    pub used: BTreeMap<String, usize>,
    pub queues: BTreeMap<String, Vec<usize>>,
    pub stats: &'a mut Stats,
    /// The particle sources' settings (by anim and source name) and those made this walk.
    pub sources: &'a mut BTreeMap<(usize, u8), PSource>,
    pub new_sources: Vec<(usize, u8)>,
    /// Per anim name: its tasks run this walk (the record's `[fe] T` of the same rank).
    pub task_seen: BTreeMap<String, usize>,
    /// Commands this side runs itself even where a handler could be fed (none: all modelled
    /// types are computed); types listed here are fed although modelled (a negative control).
    pub feed_types: &'a [u16],
    /// Anims whose commands (but the flow's) are all fed: those on nodes this side does not
    /// make (camera_jiggle: the player's camera_effects, the camera's tether).
    pub feed_anims: &'a [String],
}

impl MHost<'_> {
    fn node(&self, n: NodeId) -> Option<&Node> {
        match self.nodes.places.get(n)? {
            Place::World(p) => at(self.tree, p),
            Place::Model(m) => self.assets.libs.get(m.0)?.models.get(m.1).map(|x| &x.node),
            Place::Loose(k, p) => at(self.nodes.loose.get(*k)?.as_ref()?, p),
            Place::Named(_) => None,
        }
    }
    fn node_mut(&mut self, n: NodeId) -> Option<&mut Node> {
        match self.nodes.places.get(n)?.clone() {
            Place::World(p) => at_mut(self.tree, &p),
            Place::Model(_) => None,
            Place::Loose(k, p) => at_mut(self.nodes.loose.get_mut(k)?.as_mut()?, &p),
            Place::Named(_) => None,
        }
    }

    /// The record's line this command's tick stands for: the anim's next line after those the
    /// walk's trace holds already.
    pub fn expected(&self, z: &Zanim, anim: &str) -> Option<&RecLine> {
        let pre = format!("{anim} ");
        let k = z.trace.as_ref().map_or(0, |t| t.iter().filter(|l| l.starts_with(&pre)).count());
        let q = self.queues.get(anim)?;
        q.get(k).map(|&i| &self.rec.lines[i])
    }
}

impl Host for MHost<'_> {
    fn database_node(&mut self, name: &[u8], scope: u8) -> Option<NodeId> {
        if scope == 3 || scope == 0 {
            if self.tree.name == name {
                return Some(self.nodes.id(Place::World(vec![])));
            }
            let mut p = vec![];
            if find_child(self.tree, name, &mut p) {
                return Some(self.nodes.id(Place::World(p)));
            }
        }
        if scope == 2 || scope == 0 {
            if let Some(m) = self.assets.find_model(name) {
                return Some(self.nodes.id(Place::Model(m)));
            }
        }
        if scope == 0 {
            // the node universe's (the camera): a node this side keeps no tree for, its matrix
            // the record's where the viewer feeds it, else the unit matrix
            self.nodes.named.entry(name.to_vec()).or_insert_with(|| {
                let mut m = [0.0; 16];
                m[0] = 1.0;
                m[5] = 1.0;
                m[10] = 1.0;
                m[15] = 1.0;
                m
            });
            return Some(self.nodes.id(Place::Named(name.to_vec())));
        }
        None
    }
    fn find_child(&mut self, parent: NodeId, name: &[u8]) -> Option<NodeId> {
        let base = self.nodes.places.get(parent)?.clone();
        let n = self.node(parent)?;
        let mut p = vec![];
        if !find_child(n, name, &mut p) {
            return None;
        }
        let place = match base {
            Place::World(mut q) => {
                q.extend(p);
                Place::World(q)
            }
            Place::Loose(k, mut q) => {
                q.extend(p);
                Place::Loose(k, q)
            }
            // a model's own nodes: never anything's (an instance is looked under, not the model)
            Place::Model(_) | Place::Named(_) => return None,
        };
        Some(self.nodes.id(place))
    }
    fn set_active(&mut self, n: NodeId, on: bool) {
        if let Some(x) = self.node_mut(n) {
            let f = x.flags();
            x.set_flags(if on { f | gamez::node::F_ACTIVE } else { f & !gamez::node::F_ACTIVE });
        }
    }
    fn active(&self, n: NodeId) -> bool {
        self.node(n).is_some_and(|x| x.flags() & gamez::node::F_ACTIVE != 0)
    }
    fn opacity(&self, n: NodeId) -> f32 {
        self.node(n).map_or(1.0, |x| x.opacity)
    }
    fn set_opacity(&mut self, n: NodeId, o: f32) {
        if let Some(x) = self.node_mut(n) {
            x.opacity = o;
        }
    }
    fn position(&self, n: NodeId) -> [f32; 3] {
        if let Some(Place::Named(k)) = self.nodes.places.get(n) {
            let m = self.nodes.named[k];
            return [m[12], m[13], m[14]];
        }
        self.node(n).map_or([0.0; 3], |x| {
            let m = x.matrix();
            [m[12], m[13], m[14]]
        })
    }
    fn set_position(&mut self, n: NodeId, p: [f32; 3]) {
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            let m = self.nodes.named.get_mut(&k).unwrap();
            m[12] = p[0];
            m[13] = p[1];
            m[14] = p[2];
            return;
        }
        if let Some(x) = self.node_mut(n) {
            let mut m = x.matrix();
            m[12] = p[0];
            m[13] = p[1];
            m[14] = p[2];
            x.set_matrix(&m);
        }
    }
    fn rotation(&self, n: NodeId) -> Option<[f32; 4]> {
        let m = self.matrix(n)?;
        Some(ui::menu::to_quat(&m))
    }
    fn set_rotation(&mut self, n: NodeId, q: [f32; 4]) {
        let mut m = match self.matrix(n) {
            Some(m) => m,
            None => return,
        };
        gamez::chars::quat_to_matrix(&q, &mut m);
        if let Some(Place::Named(k)) = self.nodes.places.get(n).cloned() {
            self.nodes.named.insert(k, m);
        } else if let Some(x) = self.node_mut(n) {
            x.set_matrix(&m);
        }
    }
    fn has_c2d(&self, _n: NodeId) -> bool {
        false
    }
    fn c2d_command(&mut self, _z: &mut Zanim, _n: NodeId, _rec: &[u8]) -> Option<bool> {
        None
    }
    fn ui_command(&mut self, z: &mut Zanim, _verb: Option<&[u8]>, _arg: Option<&[u8]>) -> Option<bool> {
        // the mission's UI commands (PlayMPEG ...): the record's result
        let (name, seq, pc) = z.cur_cmd()?;
        self.fed(z, &name, seq, pc, exec::ty::UI_COMMAND, None, None)
    }
    fn node_name(&self, n: NodeId) -> Option<Vec<u8>> {
        match self.nodes.places.get(n)? {
            Place::Named(k) => Some(k.clone()),
            _ => self.node(n).map(|x| x.name.clone()),
        }
    }
    fn nodes_named(&mut self, name: &[u8]) -> Vec<NodeId> {
        fn walk(n: &Node, name: &[u8], path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if n.name == name {
                out.push(path.clone());
            }
            for (i, c) in n.children.iter().enumerate() {
                path.push(i);
                walk(c, name, path, out);
                path.pop();
            }
        }
        let mut out = vec![];
        for (i, c) in self.tree.children.iter().enumerate() {
            let mut p = vec![i];
            walk(c, name, &mut p, &mut out);
        }
        out.into_iter().map(|p| self.nodes.id(Place::World(p))).collect()
    }
    fn new_node(&mut self, name: &[u8]) -> Option<NodeId> {
        self.nodes.loose.push(Some(Node::new(gamez::node::Kind::Node, name.to_vec(), gamez::node::default_params())));
        let k = self.nodes.loose.len() - 1;
        Some(self.nodes.id(Place::Loose(k, vec![])))
    }
    fn world_model(&mut self, name: &[u8]) -> Option<NodeId> {
        let m = self.assets.find_model(name)?;
        Some(self.nodes.id(Place::Model(m)))
    }
    fn create_instance(&mut self, model: NodeId, copy: bool) -> Option<NodeId> {
        let Some(Place::Model(m)) = self.nodes.places.get(model).cloned() else { return None };
        let inst = self.assets.instance_of(m)?;
        let mname = self.assets.libs[m.0].models[m.1].node.name.clone();
        let mut name = mname;
        name.extend_from_slice(b":zanim_instance");
        let n = if copy {
            let mut n = inst;
            n.name = name;
            n
        } else {
            let mut n = Node::new(gamez::node::Kind::Node, name, gamez::node::default_params());
            n.set_ty(3);
            n.children.push(inst);
            n
        };
        self.nodes.loose.push(Some(n));
        let k = self.nodes.loose.len() - 1;
        Some(self.nodes.id(Place::Loose(k, vec![])))
    }
    fn add_to_world(&mut self, n: NodeId) -> bool {
        let Some(Place::Loose(k, p)) = self.nodes.places.get(n).cloned() else { return false };
        if !p.is_empty() {
            return false;
        }
        let Some(node) = self.nodes.loose[k].take() else { return false };
        self.tree.children.push(node);
        let i = self.tree.children.len() - 1;
        for pl in &mut self.nodes.places {
            if let Place::Loose(kk, q) = pl {
                if *kk == k {
                    let mut w = vec![i];
                    w.extend(q.iter().copied());
                    *pl = Place::World(w);
                }
            }
        }
        self.nodes.added.push(i);
        true
    }
    fn world_matrix(&self, n: NodeId) -> Option<[f32; 16]> {
        match self.nodes.places.get(n)? {
            Place::Named(k) => self.nodes.named.get(k).copied(),
            Place::World(p) => {
                // BuildMTW: the node's matrix through each parent's, the world's own last
                let mut m = at(self.tree, p)?.matrix();
                for d in (0..p.len()).rev() {
                    let parent = at(self.tree, &p[..d])?;
                    if d == 0 {
                        break;
                    }
                    m = mul(&m, &parent.matrix());
                }
                Some(m)
            }
            _ => None,
        }
    }
    fn matrix(&self, n: NodeId) -> Option<[f32; 16]> {
        if let Some(Place::Named(k)) = self.nodes.places.get(n) {
            return self.nodes.named.get(k).copied();
        }
        self.node(n).map(|x| x.matrix())
    }
    fn before_task(&mut self, z: &mut Zanim, a: usize) {
        let Some(name) = z.anim_name(a).map(|n| String::from_utf8_lossy(n).into_owned()) else { return };
        let k = self.task_seen.entry(name.clone()).or_default();
        let nth = *k;
        *k += 1;
        let Some(ti) = self.rec.tasks.iter().enumerate().filter(|t| t.1.0 == name).nth(nth).map(|t| t.0) else { return };
        let t = &self.rec.tasks[ti];
        // the valves the game (or the tasks before) set: the record's where they differ here
        for (n, v) in &t.3 {
            let i = match z.valve_by_name(n.as_bytes()) {
                Some(i) => i,
                None => z.valve_create(n.as_bytes(), 2),
            };
            if z.valves[i].value != *v as u16 {
                z.set_valve(i, *v);
                *self.stats.valves_fed.entry(n.clone()).or_default() += 1;
            }
        }
        if z.anims[a].paused != t.2 {
            z.anims[a].paused = t.2;
            *self.stats.paused_fed.entry(name.clone()).or_default() += 1;
        }
        // sequences the game's code started (CZAnim::ActivateSequence by name: an AI's
        // on_aware ...): a sequence the record runs from its first command this walk that runs
        // not here and no CALL_SEQUENCE of the anim's lines names
        if let Some(q) = self.queues.get(&name) {
            let lines: Vec<&RecLine> = q.iter().map(|&i| &self.rec.lines[i]).filter(|l| l.task.is_none_or(|k| k == ti)).collect();
            let called: Vec<usize> = lines
                .iter()
                .filter(|l| l.ty == exec::ty::CALL_SEQUENCE)
                .filter_map(|l| z.call_seq_target(a, l.seq, l.pc))
                .collect();
            let mut started = vec![];
            for l in &lines {
                if started.contains(&l.seq) || called.contains(&l.seq) {
                    continue;
                }
                started.push(l.seq);
                if l.pc == 28 && z.anims[a].state == 4 && !z.seq_running(a, l.seq) && !z.anims[a].paused {
                    z.start_seq(a, l.seq);
                    *self.stats.seqs_fed.entry(format!("{name} {}", l.seq)).or_default() += 1;
                }
            }
        }
    }
    fn feeds(&mut self, z: &Zanim, ty: u16) -> bool {
        if self.feed_types.contains(&ty) {
            return true;
        }
        let Some(a) = z.cur_anim else { return false };
        z.anim_name(a).is_some_and(|n| self.feed_anims.iter().any(|f| f.as_bytes() == n))
    }
    fn other_begin(&mut self, z: &mut Zanim, ty: u16, pc: usize) -> bool {
        // a begin that draws from rand (WAIT's range): the record's drawn value, from its [fe] R
        let Some((name, seq, rel)) = z.cur_cmd() else { return false };
        let Some(e) = self.expected(z, &name).cloned() else { return false };
        if e.seq != seq || e.pc != rel || e.ty != ty {
            return false;
        }
        if ty != exec::ty::WAIT {
            // a command this side does not run: its begin is the record's too (its tick fed)
            return true;
        }
        let Some((_, _, _, words)) = &e.r else { return false };
        if ty == exec::ty::WAIT && words.len() > 2 {
            let a = z.cur_anim.unwrap();
            z.anims[a].seq[pc + 8..pc + 12].copy_from_slice(&words[2].to_le_bytes());
            *self.stats.fed.entry("WAIT's rand draw".into()).or_default() += 1;
            return true;
        }
        false
    }
    fn other(&mut self, z: &mut Zanim, ty: u16, pc: usize, dt: &mut f32) -> Option<bool> {
        let (name, seq, rel) = z.cur_cmd()?;
        if ty == 0x1B && !self.feeds(z, ty) {
            // PARTICLE_SOURCE (zAnimParticleSourceTick) on the source's settings
            let a = z.cur_anim?;
            let b = &z.anims[a].seq;
            let rec = b[pc..pc + (u32::from_le_bytes(b[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let (name, node) = (rec[0xC], rec[0xD]);
            let flags = u32::from_le_bytes(rec[4..8].try_into().unwrap());
            let node_world = if flags & 0x20 != 0 {
                z.get_node(self, a, node as usize, false).and_then(|n| self.world_matrix(n)).map(|m| [m[12], m[13], m[14]])
            } else {
                None
            };
            if !self.sources.contains_key(&(a, name)) {
                self.sources.insert((a, name), PSource::new());
                self.new_sources.push((a, name));
            }
            let args = |t: u8| z.arg_pnt(a, t);
            self.sources.get_mut(&(a, name)).unwrap().command(&rec, &args, node_world);
            return Some(true);
        }
        if ty == 0x22 && !self.feeds(z, ty) {
            // IRIS_EFFECT (func_00264610)
            let a = z.cur_anim?;
            let rec = z.anims[a].seq[pc..pc + (u32::from_le_bytes(z.anims[a].seq[pc..pc + 4].try_into().unwrap()) >> 18) as usize].to_vec();
            let timer = z.cmd_timer();
            return match self.effect.iris_command(&rec, timer, dt) {
                Ok(d) => Some(d),
                Err(e) => {
                    z.refused.get_or_insert(e);
                    Some(true)
                }
            };
        }
        self.fed(z, &name, seq, rel, ty, Some(pc), Some(dt))
    }
}

impl MHost<'_> {
    /// A command's result from the record: the anim's next line, which must be this command
    /// (sequence, offset, type); its `[fe] R` sets the dT left and the record's bytes.
    #[allow(clippy::too_many_arguments)]
    fn fed(&mut self, z: &mut Zanim, anim: &str, seq: usize, pc: usize, ty: u16, abs: Option<usize>, dt: Option<&mut f32>) -> Option<bool> {
        let Some(e) = self.expected(z, anim).cloned() else {
            z.refused.get_or_insert(format!("{anim} {seq} {pc} {ty:x}: the record has no more lines of the anim this walk"));
            return Some(true);
        };
        if e.seq != seq || e.pc != pc || e.ty != ty {
            z.refused.get_or_insert(format!("{anim} {seq} {pc} {ty:x} here, the record's next is {}", e.key()));
            return Some(true);
        }
        *self.stats.fed.entry(ui::zanim::cmd_name(ty).map(str::to_string).unwrap_or(format!("{ty:#x}"))).or_default() += 1;
        if let (Some(abs), Some(dt), Some((_, out, _, words))) = (abs, dt, &e.r) {
            *dt = *out;
            if let Some(a) = z.cur_anim {
                let b = &mut z.anims[a].seq;
                for (k, w) in words.iter().enumerate() {
                    if abs + 4 * k + 4 <= b.len() && k > 0 {
                        b[abs + 4 * k..abs + 4 * k + 4].copy_from_slice(&w.to_le_bytes());
                    }
                }
            }
        }
        Some(e.done)
    }
}

/// The mission's ZAnim, its host's state and the effect.
pub struct Mission {
    pub z: Zanim,
    pub nodes: Nodes,
    pub effect: PipeEffect,
    pub stats: Stats,
    /// The anims of the mission's and common sets, by name.
    pub names: std::collections::HashSet<String>,
    /// Types fed although modelled (negative controls).
    pub feed_types: Vec<u16>,
    /// Anims fed whole (but their flow): `MZ_FEED_ANIMS`, default camera_jiggle.
    pub feed_anims: Vec<String>,
    /// The first divergence (frame, what).
    pub diverged: Option<(u32, String)>,
    /// The particle sources' settings, the record's source each is (`[pt] M`'s pointer), and the
    /// comparisons: (ticks whose settings words agree, differ, sources not matched to the record's).
    pub sources: BTreeMap<(usize, u8), PSource>,
    pub source_ptr: BTreeMap<(usize, u8), u32>,
    pub ptrs_seen: std::collections::HashSet<u32>,
    pub source_check: (usize, usize, usize, usize),
    pub source_diffs: Vec<String>,
}

impl Mission {
    /// `CMission::ZAnimLoad` (the map's mzanim.zar, then run/czanim.zar: every set of each) and
    /// `CMission::Start`'s "common" then "mission" started.
    pub fn new(
        mzanim: &[ui::zanim::Set],
        czanim: &[ui::zanim::Set],
        valves: &[(String, i32)],
        tree: &mut Node,
        assets: &mut gamez::world::Assets,
    ) -> Mission {
        let mut z = Zanim::new();
        z.trace = Some(vec![]);
        for (n, v) in valves {
            let i = z.valve_create(n.as_bytes(), 2);
            z.set_valve(i, *v);
        }
        let mut names = std::collections::HashSet::new();
        for sets in [mzanim, czanim] {
            let mut seen: Vec<Vec<u8>> = vec![];
            for s in sets {
                if seen.contains(&s.name) {
                    continue;
                }
                seen.push(s.name.clone());
                z.load_set(sets, &s.name);
            }
        }
        for s in z.sets.iter() {
            let n = s.name.as_deref().unwrap_or(b"");
            if n.eq_ignore_ascii_case(b"mission") || n.eq_ignore_ascii_case(b"common") {
                for &a in &s.anims {
                    if let Some(x) = z.anim_name(a) {
                        names.insert(String::from_utf8_lossy(x).into_owned());
                    }
                }
            }
        }
        let mut m = Mission {
            z,
            nodes: Nodes::default(),
            effect: PipeEffect::default(),
            stats: Stats::default(),
            names,
            feed_types: vec![],
            sources: BTreeMap::new(),
            source_ptr: BTreeMap::new(),
            ptrs_seen: Default::default(),
            source_check: (0, 0, 0, 0),
            source_diffs: vec![],
            feed_anims: std::env::var("MZ_FEED_ANIMS")
                .unwrap_or_else(|_| "camera_jiggle".into())
                .split(',')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect(),
            diverged: None,
        };
        let empty = RecFrame::default();
        let mut host = MHost {
            tree,
            assets,
            nodes: &mut m.nodes,
            effect: &mut m.effect,
            rec: &empty,
            used: BTreeMap::new(),
            task_seen: BTreeMap::new(),
            queues: BTreeMap::new(),
            stats: &mut m.stats,
            feed_types: &[],
            feed_anims: &[],
            sources: &mut m.sources,
            new_sources: vec![],
        };
        for set in [b"common".as_slice(), b"mission"] {
            if let Some(si) = m.z.set_index(set, false) {
                m.z.start_set(&mut host, si);
            }
        }
        m
    }

    /// One scheduler walk against the record's: the game's activations and valves first (as the
    /// record shows them), every task ticked at the walk's dT, the lines compared. `Err` at the
    /// first divergence.
    pub fn tick(&mut self, tree: &mut Node, assets: &mut gamez::world::Assets, rec: &RecFrame) -> Result<(), String> {
        if !rec.walked {
            if !rec.lines.is_empty() {
                return Err(format!("frame {}: lines but no walk", rec.frame));
            }
            return Ok(());
        }
        let mut queues: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, l) in rec.lines.iter().enumerate() {
            queues.entry(l.anim.clone()).or_default().push(i);
        }
        let feed = std::mem::take(&mut self.feed_types);
        let fanims = std::mem::take(&mut self.feed_anims);
        let mut host = MHost {
            tree,
            assets,
            nodes: &mut self.nodes,
            effect: &mut self.effect,
            rec,
            used: BTreeMap::new(),
            task_seen: BTreeMap::new(),
            queues,
            stats: &mut self.stats,
            feed_types: &feed,
            feed_anims: &fanims,
            sources: &mut self.sources,
            new_sources: vec![],
        };
        // the valves the game set since the last walk (records with [fe] v lines)
        let set_valves = |z: &mut Zanim, st: &mut Stats, vs: &[(String, i32)]| {
            for (n, v) in vs {
                let i = match z.valve_by_name(n.as_bytes()) {
                    Some(i) => i,
                    None => z.valve_create(n.as_bytes(), 2),
                };
                if z.valves[i].value as i32 != *v as u16 as i32 {
                    z.set_valve(i, *v);
                    *st.valves_fed.entry(n.clone()).or_default() += 1;
                }
            }
        };
        // (each task's valves are set before it runs: MHost::before_task)
        // the game's activations: an anim the record ticks that no task here runs
        let running: std::collections::HashSet<String> = self.z.task_names();
        let called: std::collections::HashSet<String> = rec
            .lines
            .iter()
            .filter(|l| l.ty == exec::ty::CALL_ANIMATION)
            .filter_map(|l| self.z.call_target(l.anim.as_bytes(), l.seq, l.pc))
            .map(|n| String::from_utf8_lossy(&n).into_owned())
            .collect();
        let mut seen = std::collections::HashSet::new();
        // with [fe] T: a copy the record runs more of than here (the SEALs' ripples, one per SEAL
        // in the water) is the game's activation too
        if !rec.tasks.is_empty() {
            let mut names: Vec<&str> = vec![];
            for t in &rec.tasks {
                if !names.contains(&t.0.as_str()) {
                    names.push(&t.0);
                }
            }
            for n in names {
                if called.contains(n) {
                    continue;
                }
                let want = rec.tasks.iter().filter(|t| t.0 == n).count();
                let fresh: Vec<usize> = (0..rec.tasks.len()).filter(|&i| rec.tasks[i].0 == n && rec.task_state[i] == 2).collect();
                let old = want - fresh.len();
                let ours = self.z.task_anims(n);
                if ours.len() > old {
                    // copies the game stopped (a SEAL out of the water): each record task of the
                    // name not new matched, in order, to a copy here whose running sequence stands
                    // where the task's first line runs; the copies left over stopped
                    let mut keep = vec![];
                    let mut at = 0;
                    for (ti, _) in rec.tasks.iter().enumerate().filter(|t| t.1.0 == n && !fresh.contains(&t.0)) {
                        let first = rec.lines.iter().find(|l| l.task == Some(ti));
                        while at < ours.len() {
                            let a = ours[at];
                            at += 1;
                            let fits = first.is_none_or(|l| self.z.seq_running(a, l.seq) && self.z.seq_pc(a, l.seq) == Some(l.pc));
                            if fits {
                                keep.push(a);
                                break;
                            }
                        }
                    }
                    if keep.len() == old {
                        for &a in &ours {
                            if !keep.contains(&a) {
                                self.z.stop(&mut host, a);
                                *host.stats.stopped.entry(n.to_string()).or_default() += 1;
                            }
                        }
                    }
                }
                if let Some(a) = self.z.get_anim(n.as_bytes()) {
                    for _ in 0..fresh.len() {
                        if self.z.activate(&mut host, a, None).is_some() {
                            *host.stats.activated.entry(n.to_string()).or_default() += 1;
                        }
                    }
                }
                if !fresh.is_empty() || ours.len() > old {
                    seen.insert(n.to_string());
                }
            }
        }
        for l in rec.lines.iter().filter(|_| rec.tasks.is_empty()) {
            if !seen.insert(l.anim.clone()) || running.contains(&l.anim) || called.contains(&l.anim) {
                continue;
            }
            if let Some(a) = self.z.get_anim(l.anim.as_bytes()) {
                if self.z.activate(&mut host, a, None).is_some() {
                    *host.stats.activated.entry(l.anim.clone()).or_default() += 1;
                }
            }
        }
        // the walk's own lines this far (activation sequences) count against the record too
        let start = self.z.trace.as_ref().map_or(0, Vec::len);
        let _ = start;
        self.z.sched_tick(&mut host, rec.dt);
        let made = std::mem::take(&mut host.new_sources);
        let mine = std::mem::take(self.z.trace.as_mut().unwrap());
        self.feed_types = feed;
        self.feed_anims = fanims;
        if let Some(r) = self.z.refused.take() {
            if std::env::var_os("MZ_TAIL").is_some() {
                for l in mine.iter().rev().take(40).rev() {
                    eprintln!("  here: {l}");
                }
            }
            return Err(format!("refused: {r}"));
        }
        // the lines: per anim in order, and the walk's order
        let theirs: Vec<String> = rec.lines.iter().map(RecLine::key).collect();
        self.stats.lines += theirs.len();
        self.stats.in_order += mine.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
        let mut per: BTreeMap<&str, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
        for l in &mine {
            per.entry(l.split(' ').next().unwrap_or("")).or_default().0.push(l);
        }
        for l in &theirs {
            per.entry(l.split(' ').next().unwrap_or("")).or_default().1.push(l);
        }
        for (a, (m, t)) in &per {
            if m != t {
                let k = m.iter().zip(t).take_while(|(x, y)| x == y).count();
                if std::env::var_os("MZ_TAIL").is_some() {
                    eprintln!("  here {m:?}\n  there {t:?}");
                }
                return Err(format!(
                    "anim {a}: line {k} here {:?}, the record's {:?} ({} here, {} there)",
                    m.get(k),
                    t.get(k),
                    m.len(),
                    t.len()
                ));
            }
        }
        let fed: usize = 0;
        let _ = fed;
        self.stats.computed += mine.len();

        set_valves(&mut self.z, &mut self.stats, &rec.valves_after);
        // an anim stopped lets go of its sources (State(5)/State(1): deleted, shut off): a later
        // activation makes new ones
        let gone: Vec<(usize, u8)> = self.sources.keys().filter(|k| !matches!(self.z.anims[k.0].state, 2..=4)).copied().collect();
        for k in gone {
            self.sources.remove(&k);
            self.source_ptr.remove(&k);
        }
        // the sources made this walk are the record's new pointers this frame, in order
        let mut fresh: Vec<u32> = vec![];
        for (p, ..) in &rec.pt {
            if !self.ptrs_seen.contains(p) && !fresh.contains(p) {
                fresh.push(*p);
            }
        }
        if fresh.len() == made.len() {
            for (k, p) in made.iter().zip(&fresh) {
                self.source_ptr.insert(*k, *p);
            }
        } else {
            self.source_check.2 += made.len();
        }
        let first: std::collections::HashSet<u32> = fresh.iter().copied().collect();
        self.ptrs_seen.extend(fresh);
        for (k, p) in &self.source_ptr {
            for (q, _, _, words) in rec.pt.iter().filter(|x| x.0 == *p) {
                if words.first().is_some_and(|w| w & 0xFF == 0) {
                    // the source off: Source::Tick (not modelled) resets a spent source to the
                    // defaults (func_0032AB20) -- this side's settings follow, not compared
                    let s = self.sources.get_mut(k).unwrap();
                    if s.active {
                        *s = PSource::new();
                        self.source_check.3 += 1;
                    }
                    continue;
                }
                let d = self.sources[k].differs(words, first.contains(q));
                if d.is_empty() {
                    self.source_check.0 += 1;
                } else {
                    self.source_check.1 += 1;
                    if self.source_diffs.len() < 10 {
                        let an = self.z.anim_name(k.0).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default();
                        let pairs: Vec<String> = d.iter().map(|&o| format!("{o:x}:{:08x}/{:08x}", self.sources[k].w[o / 4], words[o / 4])).collect();
                        self.source_diffs.push(format!("frame {}: {an} source {} ({p:x}): {}", rec.frame, k.1, pairs.join(" ")));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Instances this side made, compared with the record's `[ms] I` tree: (equal nodes, differing).
pub fn compare_instances(tree: &Node, rec: &RecFrame) -> (usize, Vec<String>) {
    let mut eq = 0;
    let mut bad = vec![];
    let roots: Vec<usize> = (0..rec.zinst.len()).filter(|&i| rec.zinst[i].0 == 0).collect();
    for (k, &r) in roots.iter().enumerate() {
        let end = roots.get(k + 1).copied().unwrap_or(rec.zinst.len());
        let want = &rec.zinst[r..end];
        let Some(n) = tree.children.iter().find(|c| c.name == want[0].1.as_bytes()) else {
            bad.push(format!("{}: not made here", want[0].1));
            continue;
        };
        let mut mine: Vec<&Node> = vec![];
        n.walk(&mut |x| mine.push(unsafe { &*(x as *const Node) }));
        for (x, w) in mine.iter().zip(want) {
            let m: [u32; 16] = x.matrix().map(f32::to_bits);
            let act = x.flags() & gamez::node::F_ACTIVE != 0;
            if m == w.4 && act == w.2 && x.opacity.to_bits() == w.3 {
                eq += 1;
            } else {
                bad.push(format!(
                    "{}: active {} / {}, opacity {:08x} / {:08x}, matrix {:08x?} / {:08x?}",
                    w.1,
                    act,
                    w.2,
                    x.opacity.to_bits(),
                    w.3,
                    &m[12..15],
                    &w.4[12..15]
                ));
            }
        }
    }
    (eq, bad)
}
