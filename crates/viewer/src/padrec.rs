//! (lane pplayer17) `--pad-rec DIR`: the viewer driven by a port record's own pad -- each mission frame's `[sim] I` line
//! (the KEY_STATEs and the sticks' raw bytes the player's controller read) and its `[sim] F` dT (the port's virtual
//! clock: its frames are not 1/60) -- from the mission's first frame, so the viewer's whole frame (the player, the
//! followers, `Combat::land`) runs on the input the record ran on. Its rounds' hits are then compared with the record's
//! `[cb] H` lines (frame, victim, shooter, in order) and each victim's death (`[cb] h .. alive 0`) with the viewer's.
//! The record read only through `gamez::runlog::open`, line by line (a record runs to 800 MB).

/// A frame's input: its dT, the buttons down (KEY_STATE 1 or 2), the sticks' raw bytes.
pub struct Frame {
    pub dt: f32,
    pub down: [bool; 16],
    pub raw: [u8; 4],
    /// the player controller's menu state after the frame (`ms`: the mission cameras' 4/5, the pop-ups')
    pub ms: Option<i32>,
    /// the player's place after the frame (`[sim] S <the player's id>`: its bits)
    pub pos: Option<[u32; 3]>,
    /// (lane pplayer18) its velW and quat from the same line, and the throttles after its PreTick (`[sim] a .. thr`)
    pub vel: Option<[u32; 3]>,
    pub quat: Option<[u32; 4]>,
    pub thr: Option<[u32; 4]>,
    /// (lane pdive) the stance button's pressure as the frame's PreTick read it (`[sim] a .. stance`'s third field,
    /// `m_held[6]`): the pad script's `pressure` (a light press 40/255), which the I line does not carry
    pub held: Option<f32>,
    /// (lane pdive) HandleLanding's plain `rand()` draws this frame (`[rand] <ra> <value>` outside a PickVariant
    /// bracket, `ra` within the `[sim] Y HandleLanding` address's function: `sim::record::Frame::landing_rand`'s rule)
    pub landing_rand: Vec<i32>,
    /// (lane pplayer18) PADREC_SEAL=ID (the record's id: census + 2): that SEAL's place and quat after the frame
    pub other: Option<([u32; 3], [u32; 4])>,
    /// (lane n22) PADREC_REMOTE=ID: that SEAL's place and state after the frame (`[sim] S ID .. pos .. st`) -- a LAN
    /// record's remote SEAL, the player's online CollidePlayers target; (lane n24) its quat and m_velW too (the player's
    /// sightings of it: its neck through the node's matrix, its speed)
    pub remote: Option<([f32; 3], i32, [f32; 4], [f32; 3])>,
    /// (lane pplayer19) the camera's CheckDIShoot entry this frame (`[sim] Ac`: its eye, matrix, mid plane, `_AutoAim`,
    /// the reticule) and the SetAimPointW calls after the player's `e` line (`[sim] Ap`: the point, normal, keep)
    pub cam: Option<sim::record::ShootLine>,
    pub aps: Vec<(Option<[f32; 3]>, Option<[f32; 3]>, bool)>,
    /// the `[sim] e` lines seen this frame (the Ap lines after the last are the camera's)
    pub e_seen: bool,
    /// (lane pplayer19) the player's top blend after its Tick (the `e` line's `top`: the anim type, its tfrac's bits)
    pub top: Option<(i32, u32)>,
    /// (lane pplayer19) the player's PickVariant calls (`[sim] Vb` .. `[sim] V kind result`, the `[rand]` draws between),
    /// each with the phase lines seen before it (0 PreTick, 1 Tick)
    pub variants: Vec<sim::record::Variant>,
    /// (the recording suite) every SEAL's `[sim] S` line after the frame (`diverge::Seal`)
    pub seals: Vec<crate::diverge::Seal>,
    /// (lane n37) the ZAnim commands ticked in the frame (`[fe] C`, PLAT_ZANIM_TRACE=4) as exec's trace writes them --
    /// `anim seq pc ty done`, the command's name dropped -- every set's (the caller keeps the mission walk's)
    pub cmds: Vec<String>,
}

/// A hit: (frame, victim id, shooter id, the victim alive after it).
pub type Hit = (u32, u32, u32, bool);

pub struct PadRec {
    pub frames: Vec<Frame>,
    /// zVid.frameNumber at the first frame (the AIs' EventTick parity: `SOCOM_FRAME0`)
    pub frame0: u32,
    pub hits: Vec<Hit>,
    /// the record carries the port's combat trace (any `[cb] ` line: a traced build prints `[cb] A`/`Ak` every
    /// mission frame). Without it the record says nothing about hits -- sn5-meet6A's and sn5-shoot's "rec none"
    /// walls (1548, 1560) were hits whose draws the record's stream holds -- so the hits are not compared.
    pub traces_hits: bool,
    /// (the recording suite) each mission frame's draws by its F number: the count and the last value
    pub rand: Vec<(u32, Option<i32>)>,
    /// the record's first `[rand] seed` (the RTC seed: the viewer's SOCOM_SEED)
    pub seed: Option<u32>,
    /// the port harness's lifts (`[sim] L <frame> <H> <y>`: PLAT_SIM_LIFT, NOT the game), by frame
    pub lifts: std::collections::BTreeMap<u32, f32>,
    pending_thr: Option<[u32; 4]>,
    /// (lane pdive) the record's `[sim] Y HandleLanding <address>`
    handle_landing: Option<u32>,
    /// (lane pplayer19) the frame's a..Ap lines precede its I line (the port prints the pad's read at the frame's end)
    pending: Pending,
}

#[derive(Default)]
struct Pending {
    cam: Option<sim::record::ShootLine>,
    aps: Vec<(Option<[f32; 3]>, Option<[f32; 3]>, bool)>,
    e_seen: bool,
    top: Option<(i32, u32)>,
    variants: Vec<sim::record::Variant>,
    phase: usize,
    vb: Option<Vec<i32>>,
    /// (lane n28) a draw in the open bracket another SEAL's (PLAT_RAND_TRACE=2's `w<id + 1>`)
    vb_other: bool,
    held: Option<f32>,
    landing_rand: Vec<i32>,
    /// (lane n37) the frame's `[fe] C` lines: its block is `[sim] F k`, the walk, then `[sim] I` -- the frame is pushed at
    /// the I line, so they wait for it (put on the frame before, the walk of k was held to k - 1's)
    cmds: Vec<String>,
}

fn hexf(s: &str) -> Option<f32> {
    sim::record::hexf(s)
}

/// (lane aifirst) The record's draws after its last `[rand] seed` before the mission's first frame, as (caller, value):
/// the front end's (the menus' and the load screen's: their count is the wall clock's, not the pad's) then the mission's
/// start's (LoadVehicles). The viewer starts at the mission with no front end: `Scene::computed_start` finds where in
/// these LoadVehicles begins (`mstart_offset`) and takes the stream from there.
pub fn pre_draws(dir: &std::path::Path) -> Result<Vec<(u32, i32)>, String> {
    use std::io::BufRead;
    let mut r = gamez::runlog::open(dir.join("run.log")).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut v = vec![];
    let mut buf = vec![];
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&buf);
        let l = l.trim_end_matches(['\n', '\r']);
        if l.starts_with("[sim] F ") {
            break;
        }
        if l.starts_with("[rand] seed") {
            v.clear();
        } else if let Some(x) = l.strip_prefix("[rand] ")
            && !x.starts_with("state")
        {
            let t: Vec<&str> = x.split_whitespace().collect();
            if let (Some(c), Some(val)) = (t.first().and_then(|c| u32::from_str_radix(c, 16).ok()), t.last().and_then(|v| v.parse().ok())) {
                v.push((c, val));
            }
        }
    }
    Ok(v)
}

/// (lane n37) The record's last `[ms] Zr` before its mission's first frame (`[sim] F 0`): rand's draws since the seed,
/// the stream's state as CPipe::RandomizeOverlay begins, and its pixel count -- the stream exactly where the frame before
/// the mission's first left it, whatever the front end drew (a LAN record traces only the PickVariant brackets' draws, so
/// `pre_draws` cannot place it).
pub fn pre_zr(dir: &std::path::Path) -> Result<Option<(u64, u64, u64)>, String> {
    use std::io::BufRead;
    let mut r = gamez::runlog::open(dir.join("run.log")).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut last = None;
    let mut buf = vec![];
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let l = String::from_utf8_lossy(&buf);
        let l = l.trim_end_matches(['\n', '\r']);
        if l.starts_with("[sim] F ") {
            break;
        }
        if let Some(x) = l.strip_prefix("[ms] Zr ") {
            let w: Vec<&str> = x.split(' ').collect();
            let d = w.get(1).and_then(|x| x.split_once(':')).and_then(|(h, l)| Some((u64::from_str_radix(h, 16).ok()? << 32) | u64::from_str_radix(l, 16).ok()?));
            let st = w.get(2).and_then(|x| u64::from_str_radix(x, 16).ok());
            let px = w.get(3).and_then(|x| x.parse().ok());
            if let (Some(d), Some(st), Some(px)) = (d, st, px) {
                last = Some((d, st, px));
            }
        }
    }
    Ok(last)
}

impl PadRec {
    pub fn read(dir: &std::path::Path) -> Result<PadRec, String> {
        use std::io::BufRead;
        let r = gamez::runlog::open(dir.join("run.log")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut pr = PadRec { frames: vec![], frame0: 0, hits: vec![], traces_hits: false, rand: vec![], seed: None, lifts: Default::default(), pending_thr: None, handle_landing: None, pending: Pending::default() };
        let (mut frame, mut dt, mut in_mission) = (0u32, f32::NAN, false);
        // the H line waits for its h line (the victim's health after it)
        let mut open_hit: Option<(u32, u32, u32)> = None;
        let mut r = r;
        let mut buf = vec![];
        loop {
            buf.clear();
            if r.read_until(b'\n', &mut buf).map_err(|e| e.to_string())? == 0 {
                break;
            }
            let l = String::from_utf8_lossy(&buf);
            let l = l.trim_end_matches(['\n', '\r']);
            // (the recording suite) a draw (`[rand] <caller..> <value>`; not a seed or state line): counted on its F
            // frame, the last value kept -- before the chain below, which takes a PickVariant's draws
            if in_mission && l.starts_with("[rand] ") && !l.starts_with("[rand] seed") && !l.starts_with("[rand] state")
                && let Some(r) = pr.rand.get_mut(frame as usize)
            {
                r.0 += 1;
                r.1 = l.rsplit(' ').next().and_then(|v| v.parse().ok()).or(r.1);
            }
            if l.starts_with("[cb] ") {
                pr.traces_hits = true;
            }
            if let Some(x) = l.strip_prefix("[sim] F ") {
                pr.pending = Pending::default();
                let t: Vec<&str> = x.split_whitespace().collect();
                frame = t.first().and_then(|v| v.parse().ok()).unwrap_or(0);
                dt = t.get(2).and_then(|v| hexf(v)).unwrap_or(f32::NAN);
                if pr.rand.len() <= frame as usize {
                    pr.rand.resize(frame as usize + 1, (0, None));
                }
                if !in_mission {
                    pr.frame0 = t.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                    in_mission = true;
                }
            } else if let Some(x) = l.strip_prefix("[sim] I ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                let state: Vec<u8> = t.first().map_or(vec![], |s| s.bytes().map(|c| (c as char).to_digit(16).unwrap_or(0) as u8).collect());
                let raw = t.iter().position(|w| *w == "raw").and_then(|i| Some([t.get(i + 1)?.parse().ok()?, t.get(i + 2)?.parse().ok()?, t.get(i + 3)?.parse().ok()?, t.get(i + 4)?.parse().ok()?]));
                let (Some(raw), true) = (raw, state.len() == 16) else { return Err(format!("frame {frame}: an I line unread: {l}")) };
                if pr.frames.len() as u32 != frame {
                    return Err(format!("frame {frame}: its I line after {} frames", pr.frames.len()));
                }
                let mut down = [false; 16];
                for (d, s) in down.iter_mut().zip(&state) {
                    *d = *s == 1 || *s == 2;
                }
                let ms = t.iter().position(|w| *w == "ms").and_then(|i| t.get(i + 1)?.parse().ok());
                pr.frames.push(Frame { dt, down, raw, ms, pos: None, vel: None, quat: None, thr: pr.pending_thr.take(), held: None, landing_rand: vec![], other: None, remote: None, cam: None, aps: vec![], e_seen: false, top: None, variants: vec![], seals: vec![], cmds: vec![] });
                let p = std::mem::take(&mut pr.pending);
                if let Some(f) = pr.frames.last_mut() {
                    (f.cam, f.aps, f.e_seen, f.top, f.variants, f.held, f.landing_rand) = (p.cam, p.aps, p.e_seen, p.top, p.variants, p.held, p.landing_rand);
                    f.cmds = p.cmds;
                }
            } else if let Some(x) = l.strip_prefix("[fe] C ") {
                let w: Vec<&str> = x.split(' ').collect();
                if w.len() >= 6 && in_mission {
                    pr.pending.cmds.push(format!("{} {} {} {} {}", w[0], w[1], w[2], w[3], w[5]));
                }
            } else if let Some(x) = l.strip_prefix("[sim] S ") {
                // (the player's id: M51's 2, the census's first after the two turrets -- checked by the caller)
                let t: Vec<&str> = x.split_whitespace().collect();
                if let (Some(s), Some(f)) = (crate::diverge::Seal::parse(&t), pr.frames.last_mut()) {
                    f.seals.push(s);
                }
                // (lane n22) the LAN record's remote SEAL (its place and state)
                if let Ok(rid) = std::env::var("PADREC_REMOTE")
                    && t.first() == Some(&rid.as_str())
                    && let Some(f) = pr.frames.last_mut()
                {
                    let at = |w: &str| t.iter().position(|x| *x == w);
                    let g = |i: usize, k: usize| t.get(i + k).and_then(|v| hexf(v));
                    f.remote = (|| {
                        let (p, q, v) = (at("pos")?, at("quat")?, at("velW")?);
                        Some((
                            [g(p, 1)?, g(p, 2)?, g(p, 3)?],
                            t.get(at("st")? + 1)?.parse().ok()?,
                            [g(q, 1)?, g(q, 2)?, g(q, 3)?, g(q, 4)?],
                            [g(v, 1)?, g(v, 2)?, g(v, 3)?],
                        ))
                    })();
                }
                let other = std::env::var("PADREC_SEAL").ok();
                if other.as_deref().is_some_and(|o| t.first() == Some(&o))
                    && let Some(f) = pr.frames.last_mut()
                {
                    let at = |w: &str| t.iter().position(|x| *x == w);
                    let h = |i: usize, k: usize| t.get(i + k).and_then(|v| hexf(v)).map(f32::to_bits);
                    f.other = (|| Some(([h(at("pos")?, 1)?, h(at("pos")?, 2)?, h(at("pos")?, 3)?], [h(at("quat")?, 1)?, h(at("quat")?, 2)?, h(at("quat")?, 3)?, h(at("quat")?, 4)?])))();
                }
                if t.first() == Some(&"2")
                    && let Some(i) = t.iter().position(|w| *w == "pos")
                    && let Some(f) = pr.frames.last_mut()
                {
                    let g = |k: usize| t.get(i + k).and_then(|v| hexf(v)).map(f32::to_bits);
                    f.pos = (|| Some([g(1)?, g(2)?, g(3)?]))();
                    let at = |w: &str| t.iter().position(|x| *x == w);
                    let h = |i: usize, k: usize| t.get(i + k).and_then(|v| hexf(v)).map(f32::to_bits);
                    f.vel = at("velW").and_then(|i| Some([h(i, 1)?, h(i, 2)?, h(i, 3)?]));
                    f.quat = at("quat").and_then(|i| Some([h(i, 1)?, h(i, 2)?, h(i, 3)?, h(i, 4)?]));
                }
            } else if let Some(x) = l.strip_prefix("[rand] seed ") {
                if pr.seed.is_none() {
                    pr.seed = x.trim().parse().ok();
                }
            } else if let Some(x) = l.strip_prefix("[sim] L ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                if let (Some(k), Some(h)) = (t.first().and_then(|v| v.parse().ok()), t.get(1).and_then(|v| v.parse().ok())) {
                    pr.lifts.insert(k, h);
                }
            } else if l == "[sim] Vb" {
                pr.pending.vb = Some(vec![]);
                pr.pending.vb_other = false;
            } else if l.starts_with("[rand] state ") {
                // (lane n27) PLAT_RAND_STATE's line before each draw: not a draw
            } else if let Some(x) = l.strip_prefix("[rand] ")
                && let Some(v) = pr.pending.vb.as_mut()
            {
                // a draw's value is its LAST word: `<ra> <value>` (PLAT_RAND_TRACE=1) or `<ra0> <ra1> <ra2> w<who> <value>`
                // (=2: lane n27 -- read as the second word, every Vb draw was lost and the player refused at tick 0)
                if let Some(r) = x.rsplit(' ').next().and_then(|r| r.parse().ok()) {
                    v.push(r);
                }
                // (lane n28) the brackets trace EVERY SEAL's PickVariant, not only the player's: on the LAN joiner's record
                // they are the remote's (w4: the host's SEAL 3) -- a draw saying whose (`w<id + 1>`) that is not the
                // player's (PADREC_PLAYER_ID) makes the bracket another SEAL's
                if let Some(w) = x.split(' ').nth(3).and_then(|w| w.strip_prefix('w')).and_then(|w| w.parse::<u32>().ok())
                    && let Some(me) = std::env::var("PADREC_PLAYER_ID").ok().and_then(|v| v.parse::<u32>().ok())
                    && w != me + 1
                {
                    pr.pending.vb_other = true;
                }
            } else if let Some(x) = l.strip_prefix("[rand] ")
                && let Some(at) = pr.handle_landing
                && let (Some(ra), Some(v)) = (x.split(' ').next(), x.rsplit(' ').next())
                && let (Ok(ra), Ok(v)) = (u32::from_str_radix(ra, 16), v.parse::<i32>())
                && ra.wrapping_sub(at) < 0x400
            {
                // (HandleLanding is 0x313 bytes in the port's -O0 build; the next function is LandingsOpen, no draw)
                pr.pending.landing_rand.push(v);
            } else if let Some(x) = l.strip_prefix("[sim] Y HandleLanding ") {
                pr.handle_landing = u32::from_str_radix(x.trim(), 16).ok();
            } else if let Some(x) = l.strip_prefix("[sim] V ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                if let (Some(rand), Some(kind), Some(result)) = (pr.pending.vb.take(), t.first().and_then(|v| v.parse().ok()), t.get(1).and_then(|v| v.parse().ok()))
                    && !std::mem::take(&mut pr.pending.vb_other)
                {
                    let phase = pr.pending.phase;
                    pr.pending.variants.push(sim::record::Variant { phase, rand, kind, result });
                }
            } else if let Some(x) = l.strip_prefix("[sim] e ") {
                pr.pending.phase += 1;
                let f = &mut pr.pending;
                f.e_seen = true;
                let t: Vec<&str> = x.split_whitespace().collect();
                f.top = t.iter().position(|w| *w == "top").and_then(|i| Some((t.get(i + 1)?.parse().ok()?, hexf(t.get(i + 3)?)?.to_bits())));
            } else if let Some(x) = l.strip_prefix("[sim] Ac ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                pr.pending.cam = sim::record::shoot_line('c', &t);
            } else if let Some(x) = l.strip_prefix("[sim] Ap ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                if pr.pending.e_seen
                    && let Some(a) = sim::record::aim_line('p', &t)
                {
                    pr.pending.aps.push((a.pt, a.norm, a.keep));
                }
            } else if l.starts_with("[sim] b ") || l.starts_with("[sim] c ") || l.starts_with("[sim] d ") {
                pr.pending.phase += 1;
            } else if let Some(x) = l.strip_prefix("[sim] a ") {
                pr.pending.phase += 1;
                // (the player's: the frame's first a line, the I line after it)
                let t: Vec<&str> = x.split_whitespace().collect();
                if let Some(i) = t.iter().position(|w| *w == "thr") {
                    let h = |k: usize| t.get(i + k).and_then(|v| hexf(v)).map(f32::to_bits);
                    pr.pending_thr = (|| Some([h(1)?, h(2)?, h(3)?, h(4)?]))();
                }
                if pr.pending.held.is_none() {
                    pr.pending.held = t.iter().position(|w| *w == "stance").and_then(|i| hexf(t.get(i + 3)?));
                }
            } else if let Some(x) = l.strip_prefix("[cb] H ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                let v = t.first().and_then(|v| v.parse().ok());
                let sh = t.iter().position(|w| *w == "sh").and_then(|i| t.get(i + 1)?.parse().ok());
                if let (Some(v), Some(sh)) = (v, sh) {
                    open_hit = Some((frame, v, sh));
                }
            } else if let Some(x) = l.strip_prefix("[cb] h ") {
                let t: Vec<&str> = x.split_whitespace().collect();
                let alive = t.iter().position(|w| *w == "alive").and_then(|i| t.get(i + 1)).is_none_or(|a| *a != "0");
                if let Some((f, v, sh)) = open_hit.take()
                    && t.first().and_then(|x| x.parse::<u32>().ok()) == Some(v)
                {
                    pr.hits.push((f, v, sh, alive));
                }
            }
        }
        if pr.frames.is_empty() {
            return Err(format!("{}: no mission frame's I line", dir.display()));
        }
        Ok(pr)
    }

    pub fn pad(&self, k: usize) -> Option<crate::play::Pad> {
        // the stance button's pressure the record's PreTick read (`m_held[6]`: sim_dive.pad's light press is
        // `pressure triangle 40`); a record without the a line's stance group pressed at full pressure (the pad
        // script's default, 255)
        self.frames.get(k).map(|f| crate::play::Pad { down: f.down, raw: f.raw, pressure: f.held.unwrap_or(1.0) })
    }

    /// (the recording suite) the first hit that parts (a hit in one list and not the other, in order, over the frames
    /// both ran): its frame (the earlier side's) and both hits as text.
    pub fn first_hit_difference(&self, ours: &[Hit], upto: u32) -> Option<(u32, String, String)> {
        if !self.traces_hits {
            return None;
        }
        let rec: Vec<&Hit> = self.hits.iter().filter(|h| h.0 < upto).collect();
        let same = rec.iter().zip(ours).take_while(|(a, b)| ***a == **b).count();
        let (a, b) = (rec.get(same).copied(), ours.get(same));
        let frame = match (a, b) {
            (None, None) => return None,
            (Some(a), Some(b)) => a.0.min(b.0),
            (Some(a), None) => a.0,
            (None, Some(b)) => b.0,
        };
        let s = |h: Option<&Hit>| h.map_or("none".into(), |h| format!("frame {} victim {} by {} alive {}", h.0, h.1, h.2, h.3 as u8));
        Some((frame, s(b), s(a)))
    }

    /// The comparison over the frames both ran (`upto`): each frame's hits in order, then each victim's death frame.
    /// The lines said; Err with the first difference.
    pub fn compare(&self, ours: &[Hit], upto: u32) -> Result<String, String> {
        if !self.traces_hits {
            return Ok(format!("the record traces no hits (no `[cb]` line); ours {} not compared", ours.len()));
        }
        let rec: Vec<&Hit> = self.hits.iter().filter(|h| h.0 < upto).collect();
        let deaths = |v: &mut dyn Iterator<Item = &Hit>| -> Vec<(u32, u32)> {
            let mut seen = std::collections::BTreeSet::new();
            v.filter(|h| !h.3 && seen.insert(h.1)).map(|h| (h.0, h.1)).collect()
        };
        let (rd, od) = (deaths(&mut rec.iter().copied()), deaths(&mut ours.iter()));
        let same = rec.iter().zip(ours).take_while(|(a, b)| a.0 == b.0 && a.1 == b.1 && a.2 == b.2 && a.3 == b.3).count();
        let said = format!(
            "{} record hits, {} the viewer's, {same} the same in order; the deaths (frame, victim): record {rd:?}, viewer {od:?}",
            rec.len(),
            ours.len()
        );
        if same == rec.len() && same == ours.len() && rd == od && !rec.is_empty() {
            Ok(said)
        } else {
            let at = |v: Option<&&Hit>| v.map(|h| format!("{h:?}")).unwrap_or("none".into());
            Err(format!("{said}; the first difference: record {} viewer {}", at(rec.get(same)), at(ours.get(same).as_ref())))
        }
    }
}
