//! The mission's first frames as the port's run left them (`tools/fe_record.sh` with
//! `ZANIM_TRACE=4`: socom-port's `modules/port_trace_mstart.cpp`, `[ms]` lines). What this side does
//! not compute yet is taken from that record, and only that:
//!
//! - **the camera** (`[ms] W`): `CAppCamera::Tick`'s tether (APTeatherCam, ClipCameraChord's world
//!   hits, the `camera_effects` node) runs in the first tick's scheduler after every entity task
//!   (appCamera_tick at priority 12.0), so its matrix is the simulation's: its 16 words, and the
//!   camera's `tag_CAMERA_PARAMS` as the mission's ZAnim CAMERA_PARAMS left them;
//! - **the SEALs' poses** (`[ms] N` / `[ms] T`): LoadVehicles' SEALs are placed by the AI map's
//!   start points (Randomize: the run's RNG) and posed by their first tick: every node's matrix.
//!
//! The SEALs themselves are made here (`client::seals::spawn`, the type whose model the record's
//! instance names; the first one the player's, with its shadow), the frame is RenderWorld's own.

/// One world frame's record.
#[derive(Clone, Debug)]
pub struct Frame {
    pub frame_number: u32,
    pub matrix: [f32; 16],
    pub params: [u8; 0x90],
    pub seals: Vec<Seal>,
    /// `[ms] R`: the camera's `m_SeeRegions` (a record made before the line: `None`).
    pub see_regions: Option<u32>,
    /// The GS field this frame's drawing went out in: the `[frame] .../frame_<F>.ppm` line (frames.c,
    /// at VBlank F) the frame's W line last precedes -- recorded fields and every PLAT_FRAME_EVERY'th
    /// have one. The port is synchronous: a frame's kicks reach the GS before the VBlank after it.
    pub field: Option<u32>,
    /// `[ms] W ... F <n>`: the vblanks counted when the frame was drawn (its kicks go out in field
    /// n + 1); records made before the word have none.
    pub vblank: Option<u32>,
    /// `[ms] X`: the texture effects' ticks (`CNode::VisualEffectsTick`: zVid.frameNumber, dt) since
    /// the last frame kept -- the first frame's all of them since DEPLOY.
    pub ticks: Vec<(u32, f32)>,
    /// `[ms] L`: the letterbox as CLetterBox::Draw found it after this frame (m_slidedir, m_curpos,
    /// each bar on).
    pub letterbox: Option<(i32, f32, bool, bool)>,
    /// `[ms] A`: the alpha buffer's dynamic list as the port's frame left it (names): checked.
    pub alpha: Option<(String, Vec<String>)>,
    /// `[ms] O`: the pipe's overlay texture (`m_overlay`) at the frame.
    pub overlay: Option<String>,
    /// `[ms] P`: the particles' texture list at the frame.
    pub particles: Vec<String>,
    /// `[ms] Z` (the line after the frame's): the overlay texture's pixels as this frame's
    /// RandomizeOverlay left them (the host's rand, tick state) -- what its alpha load sends.
    pub noise: Option<Vec<u8>>,
    /// The next frame's `[ms] Z`: the pixels this frame's RandomizeOverlay leaves (after
    /// RenderWorld) -- what the loads CCoreState::Tick queues after it send.
    pub noise_after: Option<Vec<u8>>,
    /// `[ms] Zr` (lane M7): RandomizeOverlay's entry this frame -- rand's draws since the seed,
    /// its state, the overlay's pixel count.
    pub rand_at: Option<(u64, u64, usize)>,
    /// `[ms] Wv` (lane M6): the rippled surfaces' vertex arrays before this frame's RenderWorld
    /// (node, visual, mesh select, the bytes) -- every surface a ripple has touched so far.
    pub ripples: Vec<(String, usize, usize, Vec<u8>)>,
    /// `[ms] Wt` (lane M7): CWaterRippleManager::Tick ran before this frame's RenderWorld, with
    /// this dT (the mission running, the HUD not pausing it); records before the line: `None`.
    pub ripple_dt: Option<f32>,
    /// `[ms] E` (lane M4): CCoreState::Tick's post effect as func_0033B5B0 / func_0033B570 found
    /// it -- zVid's renderBuf and displayBuf, then the pipe's words 0x6D0-0x71F (the effect's
    /// colour: the kick count, the RGBAQ word, the ALPHA word; m_color0 the same; m_color1; the
    /// overlay's). Tick state: the effect's level is the brightness the video thread reads back.
    pub post: Option<(u32, u32, [u32; 20])>,
    /// `[ms] V` (lane M4): each character set's TestFOV -- its buffer's name, the count it
    /// returned, and per node (name, active, GetBBox's min/max, its matrix).
    pub sets: Vec<SetTest>,
    /// `[ms] Pb` / `[ms] Pe` (lane M4): the particle buffer Particle::Render filled, in buffer order.
    pub pbuf: Option<Vec<Particle>>,
    /// `[hd]` (lane M6): the HUD's 2D leaves as CCoreState::Tick drew them after this frame's
    /// RenderWorld, in draw order (records near the recorded fields only).
    pub hud: Option<Vec<HudLeaf>>,
    /// `[ms] I` (lane M8): the world's ZAnim instances before RenderWorld (CZAnim::CreateInstanceNode's
    /// `<model>:zanim_instance`, added to the world: the objective's drop arrow) -- tick state.
    pub zinst: Vec<ZInst>,
    /// `[ms] Ct` (lane M8): CClutterAnimManager::l_Tick's dT for each tick since the last frame.
    pub clutter_dt: Vec<f32>,
    /// `[ms] Ce` (lane M8): zVid.frameTime and the clutter's effectors before RenderWorld.
    pub clutter_fx: Option<(f32, Vec<pkt::frame::clutter::Effector>)>,
    /// `[ms] Ca` (lane M8): the clutter's animations after RenderWorld (the prop's rows 0-2, the
    /// lean, m_14, m_18, m_1c, m_20) -- checked.
    pub clutter_anims: Option<Vec<[f32; 19]>>,
}

/// One node of a ZAnim instance's tree (`[ms] I`), in preorder.
#[derive(Clone, Debug)]
pub struct ZInst {
    pub depth: usize,
    /// The instance's index among the world's children and their count.
    pub index: usize,
    pub count: usize,
    pub name: String,
    pub active: bool,
    pub opacity: f32,
    pub has_visuals: bool,
    pub has_mesh: bool,
    pub matrix: [f32; 16],
}

/// One HUD draw call (`[hd]`, socom-port's modules/port_trace_hud.cpp): the state the leaf's
/// packet is built from, as the tick left it.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum HudLeaf {
    /// `CHUD::DrawPhase(phase)`.
    Phase(i32),
    /// `C2DBitmap::Draw(cam)` (no matrix) or `Draw(m, mgr)` (the matrix).
    Bitmap {
        on: bool,
        first: bool,
        flags: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        prim: u32,
        rgb: [[f32; 4]; 2],
        uv: [[f32; 4]; 2],
        texture: Option<String>,
        m: Option<[f32; 16]>,
    },
    /// `C2DString::Draw(cam)` (`reloc` false) or `Draw(mgr, cam, depth)`.
    Str {
        reloc: bool,
        on: bool,
        flags: u32,
        num_chars: i32,
        depth: i32,
        font: String,
        pos: [f32; 2],
        scale: f32,
        scale2: f32,
        off: [f32; 2],
        color: [f32; 4],
        centered: bool,
        right: bool,
        bright: bool,
        first_char: u32,
        spacing: f32,
        length: f32,
        num_lines: i32,
        short_length: i32,
        charwidth: f32,
        ty: i32,
        text: Vec<u8>,
    },
    /// `C2DPoly::Draw(cam)`.
    Poly {
        on: bool,
        flags: u32,
        prim: u32,
        rgb: [[f32; 4]; 3],
        uv: [[f32; 4]; 3],
        vertex: [[f32; 4]; 3],
        texture: Option<String>,
    },
    /// `C2DLine::Draw(cam)`: the object's words.
    Line { on: bool, flags: u32, words: Vec<u32> },
}

fn f4(w: &[u32]) -> [f32; 4] {
    std::array::from_fn(|i| f32::from_bits(w[i]))
}

/// A `[hd]` line's leaf (after `[hd]`).
fn hud_leaf(kind: &str, it: &mut std::str::SplitAsciiWhitespace, line: &str) -> Option<HudLeaf> {
    let hex = |s: Option<&str>| s.and_then(|x| u32::from_str_radix(x, 16).ok());
    let int = |s: Option<&str>| s.and_then(|x| x.parse::<i32>().ok());
    Some(match kind {
        "P" => HudLeaf::Phase(int(it.next())?),
        "b" => {
            let m = it.next()? == "m";
            let on = it.next()? == "1";
            let first = it.next()? == "1";
            let flags = hex(it.next())?;
            let (x, y, w, h) = (int(it.next())?, int(it.next())?, int(it.next())?, int(it.next())?);
            let prim = hex(it.next())?;
            let v = words(it, 16)?;
            let tex = it.next()?;
            let mw = if m { Some(m16(&words(it, 16)?)) } else { None };
            HudLeaf::Bitmap {
                on,
                first,
                flags,
                x,
                y,
                w,
                h,
                prim,
                rgb: [f4(&v[0..4]), f4(&v[4..8])],
                uv: [f4(&v[8..12]), f4(&v[12..16])],
                texture: (tex != "-").then(|| tex.to_string()),
                m: mw,
            }
        }
        "s" => {
            let reloc = it.next()? == "r";
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            let num_chars = int(it.next())?;
            let depth = int(it.next())?;
            let font = it.next()?.to_string();
            let v = words(it, 10)?;
            let centered = it.next()? == "1";
            let right = it.next()? == "1";
            let bright = it.next()? == "1";
            let first_char = it.next()?.parse().ok()?;
            let spacing = f32::from_bits(hex(it.next())?);
            let length = f32::from_bits(hex(it.next())?);
            let num_lines = int(it.next())?;
            let short_length = int(it.next())?;
            let charwidth = f32::from_bits(hex(it.next())?);
            let ty = int(it.next())?;
            // the text: between the first and the last quote, \xNN escapes
            let a = line.find('"')?;
            let b = line.rfind('"')?;
            let raw = line.get(a + 1..b)?.as_bytes();
            let mut text = vec![];
            let mut i = 0;
            while i < raw.len() {
                if raw[i] == b'\\' && raw.get(i + 1) == Some(&b'x') && i + 3 < raw.len() {
                    text.push(u8::from_str_radix(std::str::from_utf8(&raw[i + 2..i + 4]).ok()?, 16).ok()?);
                    i += 4;
                } else {
                    text.push(raw[i]);
                    i += 1;
                }
            }
            HudLeaf::Str {
                reloc,
                on,
                flags,
                num_chars,
                depth,
                font,
                pos: [f32::from_bits(v[0]), f32::from_bits(v[1])],
                scale: f32::from_bits(v[2]),
                scale2: f32::from_bits(v[3]),
                off: [f32::from_bits(v[4]), f32::from_bits(v[5])],
                color: f4(&v[6..10]),
                centered,
                right,
                bright,
                first_char,
                spacing,
                length,
                num_lines,
                short_length,
                charwidth,
                ty,
                text,
            }
        }
        "p" => {
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            let (_x, _y) = (int(it.next())?, int(it.next())?);
            let prim = hex(it.next())?;
            let v = words(it, 36)?;
            let tex = it.next()?;
            HudLeaf::Poly {
                on,
                flags,
                prim,
                rgb: [f4(&v[0..4]), f4(&v[4..8]), f4(&v[8..12])],
                uv: [f4(&v[12..16]), f4(&v[16..20]), f4(&v[20..24])],
                vertex: [f4(&v[24..28]), f4(&v[28..32]), f4(&v[32..36])],
                texture: (tex != "-").then(|| tex.to_string()),
            }
        }
        "l" => {
            let on = it.next()? == "1";
            let flags = hex(it.next())?;
            HudLeaf::Line { on, flags, words: it.filter_map(|x| u32::from_str_radix(x, 16).ok()).collect() }
        }
        _ => return None,
    })
}

/// One character set's view test as the port's record has it.
#[derive(Clone, Debug)]
pub struct SetTest {
    pub buffer: String,
    pub visible: i32,
    pub nodes: Vec<(String, bool, [f32; 6], [f32; 16])>,
}

/// One particle buffer element (zparticle.h's BufferElement and what its draw reads of its
/// instance and source).
#[derive(Clone, Debug)]
pub struct Particle {
    pub draw_type: i32,
    pub tint: i32,
    pub texture: Option<String>,
    pub color: [f32; 4],
    pub scale: f32,
    pub depth: f32,
    /// The instance's m_10 (a streak's start, a rotated one's angle and spin) and m_pos.
    pub m10: [f32; 4],
    pub pos: [f32; 4],
    /// The source's m_streakLen and m_streakFade (records before them: `None`).
    pub streak: Option<[f32; 2]>,
}

/// A world child with a mesh of its own (a SEAL), its tree in preorder.
#[derive(Clone, Debug)]
pub struct Seal {
    pub name: String,
    pub model: String,
    pub matrix: [f32; 16],
    /// (depth, name, active, matrix) in preorder; empty past the record's first 8 frames.
    pub tree: Vec<(usize, String, bool, [f32; 16])>,
    /// `a0` (lane M6): the node's m_socom2_a0, its ground test's shade (records before it: None).
    pub shade: Option<i8>,
}

fn words(it: &mut dyn Iterator<Item = &str>, n: usize) -> Option<Vec<u32>> {
    (0..n).map(|_| it.next().and_then(|w| u32::from_str_radix(w, 16).ok())).collect()
}

fn m16(w: &[u32]) -> [f32; 16] {
    std::array::from_fn(|i| f32::from_bits(w[i]))
}

/// The mission's world frames recorded after the load (`[fe] D`): those with SEALs, in order.
pub fn read(log: &str) -> Vec<Frame> {
    let mut out: Vec<Frame> = vec![];
    let mut after = false;
    let mut ticks: Vec<(u32, f32)> = vec![];
    let mut ripple_dt: Option<f32> = None;
    let mut clutter_dt: Vec<f32> = vec![];
    for l in log.lines() {
        if l.starts_with("[fe] D ") {
            after = true;
            continue;
        }
        if !after {
            continue;
        }
        let mut it = l.split_ascii_whitespace();
        match (it.next(), it.next()) {
            (Some("[ms]"), Some("W")) => {
                let Some(n) = it.next().and_then(|s| s.parse().ok()) else { continue };
                let Some(w) = words(&mut it, 16 + 36) else { continue };
                let mut params = [0u8; 0x90];
                for (i, x) in w[16..].iter().enumerate() {
                    params[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
                }
                let vblank = match (it.next(), it.next()) {
                    (Some("F"), Some(v)) => v.parse().ok(),
                    _ => None,
                };
                out.push(Frame {
                    frame_number: n,
                    matrix: m16(&w),
                    params,
                    seals: vec![],
                    see_regions: None,
                    field: None,
                    vblank,
                    ticks: std::mem::take(&mut ticks),
                    ripple_dt: ripple_dt.take(),
                    clutter_dt: std::mem::take(&mut clutter_dt),
                    clutter_fx: None,
                    clutter_anims: None,
                    letterbox: None,
                    alpha: None,
                    overlay: None,
                    particles: vec![],
                    noise: None,
                    noise_after: None,
                    rand_at: None,
                    ripples: vec![],
                    post: None,
                    sets: vec![],
                    pbuf: None,
                    hud: None,
                    zinst: vec![],
                });
            }
            (Some("[ms]"), Some("Zr")) => {
                let _n = it.next();
                let draws = it.next().and_then(|d| d.split_once(':')).and_then(|(h, l)| Some(u64::from_str_radix(h, 16).ok()? << 32 | u64::from_str_radix(l, 16).ok()?));
                let st = it.next().and_then(|x| u64::from_str_radix(x, 16).ok());
                let px = it.next().and_then(|x| x.parse::<usize>().ok());
                if let (Some(d), Some(st), Some(px), Some(f)) = (draws, st, px, out.last_mut()) {
                    f.rand_at = Some((d, st, px));
                }
            }
            (Some("[ms]"), Some("Ct")) => {
                if let Some(d) = it.next().and_then(|s| u32::from_str_radix(s, 16).ok()) {
                    clutter_dt.push(f32::from_bits(d));
                }
            }
            (Some("[ms]"), Some("Ce")) => {
                let _n = it.next();
                let (Some(ft), Some(n)) = (words(&mut it, 1), it.next().and_then(|s| s.parse::<usize>().ok())) else {
                    continue;
                };
                let mut fx = vec![];
                for _ in 0..n {
                    let Some(_name) = it.next() else { break };
                    let Some(w) = words(&mut it, 4) else { break };
                    let mut look = it.clone();
                    let vel = if look.next() == Some("-") {
                        it.next();
                        None
                    } else {
                        words(&mut it, 3).map(|v| [f32::from_bits(v[0]), f32::from_bits(v[1]), f32::from_bits(v[2])])
                    };
                    let Some(r) = words(&mut it, 6) else { break };
                    let f = |k: usize, w: &[u32]| f32::from_bits(w[k]);
                    fx.push(pkt::frame::clutter::Effector {
                        pos: [f(0, &w), f(1, &w), f(2, &w)],
                        radius: f(3, &w),
                        vel,
                        c: [f(0, &r), f(1, &r), f(2, &r)],
                        v18: [f(3, &r), f(4, &r), f(5, &r)],
                    });
                }
                if let Some(fr) = out.last_mut() {
                    fr.clutter_fx = Some((f32::from_bits(ft[0]), fx));
                }
            }
            (Some("[ms]"), Some("Ca")) => {
                if let Some(fr) = out.last_mut() {
                    fr.clutter_anims = Some(vec![]);
                }
            }
            (Some("[ms]"), Some("Ca.")) => {
                let Some(w) = words(&mut it, 19) else { continue };
                if let Some(Some(v)) = out.last_mut().map(|f| f.clutter_anims.as_mut()) {
                    v.push(std::array::from_fn(|i| f32::from_bits(w[i])));
                }
            }
            (Some("[ms]"), Some("Wt")) => {
                let _n = it.next();
                ripple_dt = it.next().and_then(|s| u32::from_str_radix(s, 16).ok()).map(f32::from_bits);
            }
            (Some("[ms]"), Some("X")) => {
                let (Some(n), Some(dt)) = (it.next().and_then(|s| s.parse().ok()), it.next().and_then(|s| u32::from_str_radix(s, 16).ok())) else {
                    continue;
                };
                ticks.push((n, f32::from_bits(dt)));
            }
            (Some("[ms]"), Some("Z")) => {
                // printed before the next frame's RenderWorld: the pixels this frame's
                // RandomizeOverlay left, which its alpha load sends (the chain goes out when the GS
                // reaches the frame's FIFO marker, after the tick has run on)
                if let (Some(h), Some(f)) = (it.next(), out.last_mut()) {
                    f.noise = (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()).collect();
                }
            }
            (Some("[ms]"), Some("A")) => {
                let name = it.next().unwrap_or("-").to_string();
                let _n = it.next();
                if let Some(f) = out.last_mut() {
                    f.alpha = Some((name, it.map(String::from).collect()));
                }
            }
            (Some("[ms]"), Some("O")) => {
                let _on = it.next();
                if let (Some(f), Some(n)) = (out.last_mut(), it.next()) {
                    f.overlay = (n != "-").then(|| n.to_string());
                }
            }
            (Some("[ms]"), Some("P")) => {
                let _n = it.next();
                if let Some(f) = out.last_mut() {
                    f.particles = it.map(String::from).collect();
                }
            }
            (Some("[ms]"), Some("E")) => {
                // zVid's buffers in decimal, the pipe's words in hex
                let (Some(rb), Some(db)) = (it.next().and_then(|x| x.parse().ok()), it.next().and_then(|x| x.parse().ok())) else {
                    continue;
                };
                let Some(w) = words(&mut it, 20) else { continue };
                if let Some(f) = out.last_mut() {
                    let mut p = [0u32; 20];
                    p.copy_from_slice(&w);
                    f.post = Some((rb, db, p));
                }
            }
            (Some("[ms]"), Some("V")) => {
                let (Some(buffer), Some(vis), Some(n)) = (it.next(), it.next().and_then(|x| x.parse().ok()), it.next().and_then(|x| x.parse::<usize>().ok())) else {
                    continue;
                };
                let mut nodes = vec![];
                for _ in 0..n {
                    let (Some(name), Some(a)) = (it.next(), it.next()) else { break };
                    let Some(w) = words(&mut it, 22) else { break };
                    let mut b = [0f32; 6];
                    for k in 0..6 {
                        b[k] = f32::from_bits(w[k]);
                    }
                    nodes.push((name.to_string(), a == "1", b, m16(&w[6..])));
                }
                if let Some(f) = out.last_mut() {
                    f.sets.push(SetTest { buffer: buffer.into(), visible: vis, nodes });
                }
            }
            (Some("[ms]"), Some("I")) => {
                let p = |x: Option<&str>| x.and_then(|x| x.parse::<usize>().ok());
                let (Some(depth), Some(index), Some(count), Some(name), Some(a)) = (p(it.next()), p(it.next()), p(it.next()), it.next(), it.next()) else {
                    continue;
                };
                let Some(w) = words(&mut it, 1) else { continue };
                let (Some(hv), Some(hm)) = (it.next(), it.next()) else { continue };
                let Some(m) = words(&mut it, 16) else { continue };
                if let Some(f) = out.last_mut() {
                    f.zinst.push(ZInst {
                        depth,
                        index,
                        count,
                        name: name.into(),
                        active: a == "1",
                        opacity: f32::from_bits(w[0]),
                        has_visuals: hv == "1",
                        has_mesh: hm == "1",
                        matrix: m16(&m),
                    });
                }
            }
            (Some("[ms]"), Some("Pb")) => {
                if let Some(f) = out.last_mut() {
                    f.pbuf = Some(vec![]);
                }
            }
            (Some("[ms]"), Some("Pe")) => {
                let _i = it.next();
                let (Some(ty), Some(tint), Some(tex)) = (it.next().and_then(|x| x.parse::<i32>().ok()), it.next().and_then(|x| x.parse::<i32>().ok()), it.next()) else {
                    continue;
                };
                let w = words(&mut it, 6).unwrap_or_default();
                let rest = words(&mut it, 8).unwrap_or_else(|| vec![0; 8]);
                let streak = words(&mut it, 2).map(|w| [f32::from_bits(w[0]), f32::from_bits(w[1])]);
                if w.len() < 6 {
                    continue;
                }
                let fl = |x: &[u32]| -> [f32; 4] { [f32::from_bits(x[0]), f32::from_bits(x[1]), f32::from_bits(x[2]), f32::from_bits(x[3])] };
                if let Some(v) = out.last_mut().and_then(|f| f.pbuf.as_mut()) {
                    v.push(Particle {
                        // the host's PARTICLE_TYPE is a byte (-fshort-enums): rec9 printed the word
                        draw_type: ty & 0xFF,
                        streak,
                        tint,
                        texture: (tex != "-").then(|| tex.to_string()),
                        color: fl(&w[0..4]),
                        scale: f32::from_bits(w[4]),
                        depth: f32::from_bits(w[5]),
                        m10: fl(&rest[0..4]),
                        pos: fl(&rest[4..8]),
                    });
                }
            }
            (Some("[ms]"), Some("Wv")) => {
                let _n = it.next();
                let (Some(node), Some(vi), Some(k), Some(nv)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
                let (Ok(vi), Ok(k), Ok(nv)) = (vi.parse::<usize>(), k.parse::<usize>(), nv.parse::<usize>()) else { continue };
                let Some(w) = words(&mut it, 4 * nv) else { continue };
                if let Some(f) = out.last_mut() {
                    f.ripples.push((node.to_string(), vi, k, w.iter().flat_map(|x| x.to_le_bytes()).collect()));
                }
            }
            (Some("[hd]"), Some("F")) => {
                if let Some(f) = out.last_mut() {
                    f.hud = Some(vec![]);
                }
            }
            (Some("[hd]"), Some(k)) => {
                if let Some(leaf) = hud_leaf(k, &mut it, l)
                    && let Some(v) = out.last_mut().and_then(|f| f.hud.as_mut())
                {
                    v.push(leaf);
                }
            }
            (Some("[ms]"), Some("L")) => {
                let _n = it.next();
                let (Some(dir), Some(pos), Some(a), Some(b)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
                if let (Some(f), Ok(dir), Ok(pos)) = (out.last_mut(), dir.parse(), u32::from_str_radix(pos, 16)) {
                    f.letterbox = Some((dir, f32::from_bits(pos), a == "1", b == "1"));
                }
            }
            (Some("[frame]"), Some(path)) => {
                let n = path.rsplit("frame_").next().and_then(|t| t.split('.').next()).and_then(|t| t.parse().ok());
                if let (Some(f), Some(n)) = (out.last_mut(), n)
                    && f.field.is_none()
                {
                    f.field = Some(n);
                }
            }
            (Some("[ms]"), Some("R")) => {
                let w: Vec<u32> = it.filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
                if let (Some(f), Some(&see)) = (out.last_mut(), w.get(2)) {
                    f.see_regions = Some(see);
                }
            }
            (Some("[ms]"), Some("N")) => {
                let (Some(name), Some(model)) = (it.next(), it.next()) else { continue };
                let Some(w) = words(&mut it, 16) else { continue };
                if let Some(f) = out.last_mut() {
                    f.seals.push(Seal {
                        name: name.into(),
                        model: model.into(),
                        matrix: m16(&w),
                        tree: vec![],
                        shade: match (it.next(), it.next()) {
                            (Some("a0"), Some(v)) => v.parse::<i32>().ok().map(|v| v as i8),
                            _ => None,
                        },
                    });
                }
            }
            (Some("[ms]"), Some("T")) => {
                let (Some(d), Some(name), Some(a)) = (it.next(), it.next(), it.next()) else { continue };
                let Some(w) = words(&mut it, 16) else { continue };
                if let Some(s) = out.last_mut().and_then(|f| f.seals.last_mut()) {
                    s.tree.push((d.parse().unwrap_or(0), name.into(), a == "1", m16(&w)));
                }
            }
            _ => {}
        }
    }
    // the load screen's frames (the menu's world, no SEAL) are not the mission's: their ticks
    // go to the next frame kept
    // the field each frame went out in: the W line's vblank count + 1 where the record has it
    // (checked against the [frame] line's inference)
    for f in out.iter_mut() {
        if let Some(v) = f.vblank {
            if let Some(g) = f.field
                && g != v + 1
            {
                eprintln!("[ms] frame {}: the [frame] line says field {g}, the vblank count {}", f.frame_number, v + 1);
            }
            f.field = Some(v + 1);
        }
    }
    for k in 1..out.len() {
        let n = out[k].noise.clone();
        out[k - 1].noise_after = n;
    }
    let mut carry: Vec<(u32, f32)> = vec![];
    let mut kept = vec![];
    for mut f in out {
        carry.append(&mut f.ticks);
        if !f.seals.is_empty() {
            f.ticks = std::mem::take(&mut carry);
            kept.push(f);
        }
    }
    kept
}

/// The record's tree over a made SEAL's node tree: every node's matrix and active bit by its path of names (the
/// record's tree holds what this side does not make -- the weapons LoadVehicle hangs on the hands,
/// `pistol` under a hand -- which are counted, not drawn). (nodes posed, this side's nodes the
/// record lacks, the record's nodes this side lacks).
pub fn apply_tree(node: &mut gamez::node::Node, tree: &[(usize, String, bool, [f32; 16])]) -> Result<(usize, usize, usize), String> {
    use std::collections::HashMap;
    let mut by_path: HashMap<Vec<String>, ([f32; 16], bool)> = HashMap::new();
    let mut stack: Vec<String> = vec![];
    for (d, name, active, m) in tree {
        stack.truncate(*d);
        stack.push(name.clone());
        by_path.entry(stack.clone()).or_insert((*m, *active));
    }
    fn walk(n: &mut gamez::node::Node, path: &mut Vec<String>, by: &HashMap<Vec<String>, ([f32; 16], bool)>, hit: &mut usize, miss: &mut usize) {
        path.push(String::from_utf8_lossy(&n.name).into_owned());
        match by.get(path) {
            Some((m, active)) => {
                n.set_matrix(m);
                n.unknown = false;
                // m_active as the tick left it (EnableMPBombGear, the items' SetActive)
                let f = n.flags() & !gamez::node::F_ACTIVE;
                n.set_flags(if *active { f | gamez::node::F_ACTIVE } else { f });
                *hit += 1;
            }
            None => *miss += 1,
        }
        for c in &mut n.children {
            walk(c, path, by, hit, miss);
        }
        path.pop();
    }
    let (mut hit, mut miss) = (0, 0);
    walk(node, &mut vec![], &by_path, &mut hit, &mut miss);
    if hit == 0 {
        return Err("no node of the record's tree".into());
    }
    Ok((hit, miss, tree.len() - hit))
}

/// Who crews each vehicle entry of the mission (`CMission::LoadVehicle`'s
/// `GetByNameMod(entry->m_character)`): vehicles.rdr's entries by name, their `character` (else
/// `vehicle`), the `UiVehicles` entries renamed to their custom type (`CreateCustomCharTypes`:
/// `UiCharType<i+1>`, made here from DEPLOY's loadout over the entry's own type). Each custom type
/// is made in `cast` with the loadout's weapons (InternalName; the ammunition the weapon's
/// default, the counts its own -- what the type's weapon list holds for the kit's SetItem).
pub fn crew(
    files: &mut gamez::files::Files,
    db: &str,
    loadout: &[ui::fe::Loadout],
    cast: &mut gamez::chars::Cast,
) -> std::collections::HashMap<Vec<u8>, usize> {
    use gamez::rdr;
    let mut out = std::collections::HashMap::new();
    let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
    let Some(z) = files.open(&format!("{dir}/{db}/readerm.zar")).and_then(|f| gamez::zar::Zar::open(&f, 0, 1)) else {
        eprintln!("[ms] {db}: no readerm.zar");
        return out;
    };
    let read = |n: &[u8]| z.root.find(n).and_then(|k| z.fetch(k)).and_then(rdr::create);
    let (Some(mission), Some(vehicles)) = (read(b"mission.rdr"), read(b"vehicles.rdr")) else {
        eprintln!("[ms] {db}: no mission.rdr / vehicles.rdr");
        return out;
    };
    let Some(list) = vehicles.item(0) else { return out };
    let mut by_entry: Vec<(Vec<u8>, Vec<u8>)> = vec![];
    for e in list.items() {
        let Some(name) = rdr::find_string(e, b"name").flatten() else { continue };
        let ch = rdr::find_string(e, b"character").flatten().or_else(|| rdr::find_string(e, b"vehicle").flatten()).unwrap_or(b"");
        by_entry.push((name.to_vec(), ch.to_vec()));
    }
    if let Some(ui) = rdr::findtag(&mission, b"UiVehicles").and_then(|f| f.value()) {
        for i in 0..if ui.is_array() { ui.count().min(32) } else { 0 } {
            let Some(want) = ui.item(i).and_then(|it| rdr::find_string(it, b"Name").flatten()) else { continue };
            let Some(e) = by_entry.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(want)) else { continue };
            let Some(l) = loadout.iter().find(|l| l.index == i) else { continue };
            let name = format!("UiCharType{}", i + 1).into_bytes();
            let weapons: Vec<gamez::chars::Weapon> = l.weapons.iter().map(|(_, n)| (n.clone(), None, 0, 0)).collect();
            if cast.chars.create_custom(&name, &e.1, weapons).is_some() {
                e.1 = name;
            } else {
                eprintln!("[ms] {}: no type {} to copy", String::from_utf8_lossy(&e.0), String::from_utf8_lossy(&e.1));
            }
        }
    }
    for (n, ch) in by_entry {
        if let Some(t) = cast.chars.find(&ch) {
            out.entry(n).or_insert(t);
        }
    }
    out
}

/// The kit's item models hung where the record's tree has them (the body's first tick's
/// ChangeToRifleMode / ReParentTo*: the tick's, taken from the record): each item node goes under
/// the node at its recorded parent's path, at the recorded place among that parent's children,
/// where the record holds a node of its name with the same children. (hung, not in the record).
pub fn hang_kit(node: &mut gamez::node::Node, kit: &[Option<gamez::node::Node>], tree: &[(usize, String, bool, [f32; 16])]) -> (usize, usize) {
    // the record's nodes: (path of names, place among the parent's children, child names)
    let mut stack: Vec<String> = vec![];
    let mut places: Vec<usize> = vec![];
    let mut recs: Vec<(Vec<String>, usize, Vec<String>)> = vec![];
    for (k, (d, name, _, _)) in tree.iter().enumerate() {
        stack.truncate(*d);
        places.truncate(*d + 1);
        while places.len() < *d + 1 {
            places.push(0);
        }
        let place = places[*d];
        places[*d] += 1;
        stack.push(name.clone());
        let kids: Vec<String> = tree[k + 1..].iter().take_while(|t| t.0 > *d).filter(|t| t.0 == d + 1).map(|t| t.1.clone()).collect();
        recs.push((stack.clone(), place, kids));
    }
    fn at<'a>(n: &'a mut gamez::node::Node, path: &[String]) -> Option<&'a mut gamez::node::Node> {
        let mut cur = n;
        for p in path {
            cur = cur.children.iter_mut().find(|c| c.name == p.as_bytes())?;
        }
        Some(cur)
    }
    let (mut hung, mut missing) = (0, 0);
    let mut used = vec![false; recs.len()];
    for item in kit.iter().flatten() {
        let name = String::from_utf8_lossy(&item.name).into_owned();
        let kids: Vec<String> = item.children.iter().map(|c| String::from_utf8_lossy(&c.name).into_owned()).collect();
        let Some(k) = (0..recs.len()).find(|&k| !used[k] && recs[k].0.len() > 1 && recs[k].0.last() == Some(&name) && recs[k].2 == kids) else {
            missing += 1;
            continue;
        };
        used[k] = true;
        let (path, place, _) = &recs[k];
        // the path below the SEAL's own node (the record's first name is the SEAL's)
        let Some(parent) = at(node, &path[1..path.len() - 1]) else {
            missing += 1;
            continue;
        };
        let i = (*place).min(parent.children.len());
        parent.children.insert(i, item.clone());
        hung += 1;
    }
    (hung, missing)
}

/// DEPLOY's outcome as the port's run left it (`[fe] D <mission> <n>`, then `[fe] L <i>
/// item/ammo/count/mags ...` per custom type): the mission and each `UiCharType<i+1>`'s weapons
/// (their InternalNames from zweapon.rdr's list) -- the front end skipped (`--mission-from`).
pub fn deploy_from_log(log: &str, weapons: &ui::equip::Weapons) -> Option<(Vec<u8>, Vec<ui::fe::Loadout>)> {
    let mut mission = None;
    let mut out = vec![];
    for l in log.lines() {
        let mut it = l.split_ascii_whitespace();
        match (it.next(), it.next()) {
            (Some("[fe]"), Some("D")) if mission.is_none() => mission = it.next().map(|m| m.as_bytes().to_vec()),
            (Some("[fe]"), Some("L")) if mission.is_some() => {
                let Some(index) = it.next().and_then(|s| s.parse().ok()) else { continue };
                if out.iter().any(|x: &ui::fe::Loadout| x.index == index) {
                    continue;
                }
                let ws = it
                    .filter_map(|w| w.split('/').next().and_then(|i| i.parse::<u8>().ok()))
                    .map(|id| (id, weapons.get(id).map_or(vec![], |w| w.name.clone())))
                    .collect();
                out.push(ui::fe::Loadout { index, base: vec![], selected: false, weapons: ws });
            }
            _ => {}
        }
    }
    mission.map(|m| (m, out))
}
