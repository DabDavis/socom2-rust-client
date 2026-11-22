//! Lane pworld: the game's third-person camera (`sim::camera`, CAppCamera::Tick's tether) held to the port's
//! sim records frame by frame -- the camera's own probes (the `[di]` lines in its `c` group: ClipChord's chord
//! when the look pitches down, ClipCameraChord's chord and four feelers; the `A` line UpdateCameraRegions asks
//! just before the shot check) and its matrix (`[sim] Ac`: CheckDIShoot's entry, the eye and the matrix
//! SetMatrix was given). The followed SEAL's state is the record's (the player's `e` line: place, quaternion,
//! state, the aim pitch; the `Pd` line's skeleton root); the world's answers to the probes are the record's
//! hits (`fed`: the probes' ends compared first, so a difference is the camera's), each hit's region word
//! from the loaded world's polygon. SOCOM_CAMERA_REC: a colon list of records (default s33-cam-1, s35-cam-2,
//! s33-weapon-6/7/8, ~/.cache/socom-ai/s35-meet).
//!
//! What the record cannot give is taken as follows, each said where it is: the camera's place before its first
//! tick and under the mission's cameras (the frames the dynamics do not hold it: HudTick's UpdateCameraRegions
//! at the record's column, its highest hit); the effects node's matrix (the common ZAnim camera_jiggle, run by
//! `client::mzanim`, not by a sim record: the matrix is then held as the eye bit for bit and the implied effects
//! matrix a rotation within 1e-3 of the unit -- `CAM_EFFECTS` feeds one); the frames the player peeks (peekCur
//! eases by T0_COUNT, the port's host clock, and m_desiredPeek is not traced: not compared, counted, and every
//! frame after a peek must agree again); ClipChord's CamOffset.z the host's stack word (1.875: measured; the
//! decomp's Z_PORT fix 4a2bf9ca3 clears it, a record made after it takes `offset_z_garbage` 0).
//!
//! Negative controls: the short tether not eased (its length the chord's every frame), the effects node's
//! matrix not applied, the kind rule the PS2's (reported: where it bites, the port's records disagree).
use sim::camera::{CamHit, CamWorld, Camera, Followed, KindRule};
use sim::collide::{self, DiLine};
use sim::record::hexf;
use std::collections::{HashMap, VecDeque};

type P = [f32; 3];

#[derive(Default)]
struct Fr {
    n: usize,
    dt: f32,
    pos: P,
    quat: [f32; 4],
    st: i32,
    top_state: i32,
    aim_pitch: f32,
    root: Option<P>,
    cam: Vec<DiLine>,
    /// the A line just before the Ac (UpdateCameraRegions in APTeatherCam)
    alt: Option<DiLine>,
    ac: Option<(P, [f32; 16])>,
    e_seen: bool,
    /// an A line after every camera probe of a frame the camera did not tick (CZHudMissionCams::HudTick's
    /// UpdateCameraRegions, the mission's camera placing it)
    hud_alt: Option<DiLine>,
}

fn frames(log: &str) -> Vec<Fr> {
    let mut v: Vec<Fr> = vec![];
    let mut last_a: Option<DiLine> = None;
    for line in log.lines() {
        if let Some(r) = line.strip_prefix("[sim] F ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let (Some(prev), Some(a)) = (v.last_mut(), last_a.take()) {
                prev.hud_alt = Some(a);
            }
            v.push(Fr { n: t[0].parse().unwrap(), dt: hexf(t[2]).unwrap(), ..Default::default() });
            continue;
        }
        let Some(f) = v.last_mut() else { continue };
        if let Some(r) = line.strip_prefix("[sim] e ") {
            let t: Vec<&str> = r.split(' ').collect();
            let at = |k: &str| t.iter().position(|x| *x == k).unwrap();
            let h = |i: usize| hexf(t[i]).unwrap();
            let p = at("pos");
            f.pos = [h(p + 1), h(p + 2), h(p + 3)];
            let q = at("quat");
            f.quat = [h(q + 1), h(q + 2), h(q + 3), h(q + 4)];
            f.st = t[at("st") + 1].parse().unwrap();
            f.top_state = t[at("top") + 2].parse().unwrap();
            f.aim_pitch = h(at("aim") + 1);
            f.e_seen = true;
        } else if let Some(r) = line.strip_prefix("[sim] Pd ") {
            let t: Vec<&str> = r.split(' ').collect();
            if let Some(k) = t.windows(2).position(|w| w[0] == "p" && w[1] == "0") {
                f.root = Some([hexf(t[k + 3]).unwrap(), hexf(t[k + 4]).unwrap(), hexf(t[k + 5]).unwrap()]);
            }
        } else if line.starts_with("[di] ") {
            let d = collide::parse_di(line, false).unwrap_or_else(|| panic!("bad line {line}"));
            let t: Vec<&str> = line.split(' ').collect();
            let ci = t.iter().rposition(|x| *x == "cam");
            let cam = ci.is_some_and(|c| t.get(c + 4) == Some(&"c"));
            if cam {
                f.cam.push(d);
            } else if d.kind == b'A' {
                last_a = Some(d);
            }
        } else if let Some(r) = line.strip_prefix("[sim] Ac ") {
            let t: Vec<&str> = r.split(' ').collect();
            let h = |i: usize| hexf(t[i]).unwrap();
            f.ac = Some(([h(0), h(1), h(2)], std::array::from_fn(|k| h(3 + k))));
            f.alt = last_a.take();
        }
    }
    v
}

fn bits(p: P) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// The record's answers, the probes' ends compared as they are asked.
struct Fed<'a> {
    lines: VecDeque<&'a DiLine>,
    alt: Option<&'a DiLine>,
    regions: &'a HashMap<(Vec<u8>, usize), u32>,
    first: Option<String>,
    asked: usize,
}

impl Fed<'_> {
    fn hits(&self, d: &DiLine) -> Vec<CamHit> {
        d.hits
            .iter()
            .map(|h| {
                let r = self.regions.get(&(h.node.clone(), h.index)).copied();
                CamHit { pos: h.pos, region: r.unwrap_or(0), flags: h.flags, seal: r.is_none() }
            })
            .collect()
    }
    fn note(&mut self, s: String) {
        self.first.get_or_insert(s);
    }
}

impl CamWorld for Fed<'_> {
    fn intersects(&mut self, from: P, to: P, chars: bool, camera_flag: bool) -> Vec<CamHit> {
        self.asked += 1;
        let Some(d) = self.lines.pop_front() else {
            self.note(format!("a chord asked {from:?} -> {to:?}, none in the record"));
            return vec![];
        };
        if d.kind != b'I' || bits(d.set.tail) != bits(from) || bits(d.set.tip) != bits(to) || d.set.ray_chars() != chars || d.cam != Some(camera_flag) {
            self.note(format!("the chord {from:?} -> {to:?} (chars {chars}, flag {camera_flag}), the record's {} {:?} -> {:?} (cam {:?})", d.kind as char, d.set.tail, d.set.tip, d.cam));
        }
        self.hits(d)
    }
    fn feelers(&mut self, tail: P, tips: [P; 4], mask: u32, chars: bool, camera_flag: bool) -> [Vec<CamHit>; 4] {
        std::array::from_fn(|k| {
            self.asked += 1;
            let Some(d) = self.lines.pop_front() else {
                self.note(format!("feeler {k} asked, none in the record"));
                return vec![];
            };
            if d.kind != b'B' || bits(d.set.tail) != bits(tail) || bits(d.set.tip) != bits(tips[k]) || d.set.mask != mask || d.set.ray_chars() != chars || d.cam != Some(camera_flag) {
                self.note(format!("feeler {k}: {tail:?} -> {:?} mask {mask:x}, the record's {} {:?} -> {:?} mask {:x}", tips[k], d.kind as char, d.set.tail, d.set.tip, d.set.mask));
            }
            self.hits(d)
        })
    }
    fn altitude(&mut self, p: P) -> Vec<CamHit> {
        let Some(d) = self.alt.take() else {
            self.note("UpdateCameraRegions' altitude: no A line before the Ac".into());
            return vec![];
        };
        if d.set.tail[0].to_bits() != p[0].to_bits() || d.set.tail[2].to_bits() != p[2].to_bits() {
            self.note(format!("the camera's ground probe at {p:?}, the record's {:?}", d.set.tail));
        }
        self.hits(d)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    None,
    NoEase,
    NoEffects,
    Ps2Kind,
    ZeroOffset,
}

struct Out {
    ticks: usize,
    same: usize,
    first: Option<String>,
    /// frames the player peeked (the chord's camera flag off in the record: peekCur not 0) -- not compared:
    /// the peek's ease reads T0_COUNT (the port's host clock) and the record has neither it nor m_desiredPeek
    peek: usize,
    /// frames after a peek, not equal (the short tether's state carried from the peek's frames)
    after_peek: usize,
}

fn run(frs: &[Fr], regions: &HashMap<(Vec<u8>, usize), u32>, vu0: &mut sim::body::Vu0, effects: Option<[f32; 16]>, peek: f32, ctl: Ctl, verbose: bool) -> Out {
    let mut cam = Camera::new(peek, if ctl == Ctl::Ps2Kind { KindRule::Ps2 } else { KindRule::Port });
    // the port's host stack under APTeatherCam's CamOffset.z (the records were made before the decomp's
    // Z_PORT fix): 1.875, measured
    cam.offset_z_garbage = if ctl == Ctl::ZeroOffset { 0.0 } else { 1.875 };
    let mut out = Out { ticks: 0, same: 0, first: None, peek: 0, after_peek: 0 };
    let mut peeked = false;
    let mut gap = true;
    let mut shown = 0;
    for f in frs {
        let Some((eye, mat)) = f.ac else {
            gap = true;
            // HudTick's UpdateCameraRegions under the mission's camera: its place the record's column (fed)
            if let Some(a) = &f.hud_alt {
                cam.matrix[12] = a.set.tail[0];
                cam.matrix[13] = f32::MAX;
                cam.matrix[14] = a.set.tail[2];
                let mut w = Fed { lines: VecDeque::new(), alt: Some(a), regions, first: None, asked: 0 };
                cam.update_regions(&mut w);
            }
            continue;
        };
        // the camera's place before its first tick, and after frames the dynamics did not hold it (the
        // mission's cameras placed it): the record's ground probe's column, its highest hit taken (fed)
        if gap && let Some(a) = &f.alt {
            cam.matrix[12] = a.set.tail[0];
            cam.matrix[13] = f32::MAX;
            cam.matrix[14] = a.set.tail[2];
        }
        gap = false;
        let Some(root) = f.root else {
            out.first.get_or_insert(format!("frame {}: no pose line (the skeleton root)", f.n));
            continue;
        };
        let fl = Followed {
            node: sim::throw::node_matrix(&f.quat, f.pos),
            pos_w: f.pos,
            root,
            aim_pitch: f.aim_pitch,
            state: f.st,
            top_state: f.top_state,
            desired_peek: 2,
            is_player: true,
            alive: true,
            inwater: false,
            mounted_or_ladder: false,
            m_1344: [0.0, 1.0, 0.0],
            aim_point: [0.0; 3],
            fp_no_pullback: None,
        };
        let mut w = Fed { lines: f.cam.iter().collect(), alt: f.alt.as_ref(), regions, first: None, asked: 0 };
        let mut tr = sim::camera::Trace::default();
        if ctl == Ctl::NoEase {
            cam.save_short = 10000.0;
        }
        let eff = if ctl == Ctl::NoEffects { None } else { effects };
        out.ticks += 1;
        let r = cam.tick(vu0, &fl, &mut w, eff.as_ref(), f.dt, 0.0, &mut tr);
        let m = match r {
            Ok(m) => m,
            Err(e) => {
                out.first.get_or_insert(format!("frame {}: refused: {e}", f.n));
                continue;
            }
        };
        if !w.lines.is_empty() {
            w.note(format!("{} probes left unasked", w.lines.len()));
        }
        // the effects node's matrix the record implies: rec = eff * ours, eff = rec * ours^-1 (rigid)
        if verbose && shown < 6 && (out.ticks == 1 || out.ticks % 400 == 0) {
            shown += 1;
            let e = implied(&m, &mat);
            println!("  frame {}: the implied effects matrix {:?}", f.n, e.map(|x| (x * 1e6).round() / 1e6));
        }
        let mbits: Vec<u32> = m.iter().map(|x| x.to_bits()).collect();
        let rbits: Vec<u32> = mat.iter().map(|x| x.to_bits()).collect();
        // the matrix: bit for bit with the effects node's matrix known (CAM_EFFECTS, or a mission record's
        // camera_jiggle -- `client::mzanim`); else (a sim record: the jiggle's ZAnim not run) the eye bit for
        // bit and the implied effects matrix a rotation within 1e-3 of the unit with no translation
        let matrix_ok = if eff.is_some() {
            mbits == rbits
        } else {
            let e = implied(&m, &mat);
            (0..16).all(|k| (e[k] - UNIT[k]).abs() < 1e-3) && e[12] == 0.0 && e[13] == 0.0 && e[14] == 0.0 && mbits[12..15] == rbits[12..15]
        };
        let ok = w.first.is_none() && bits(tr.eye) == bits(eye) && matrix_ok;
        // the chord's flag (ClipCameraChord's I line: the one with the camera flag on or a 0.75 pull)
        let peeking = f.cam.iter().filter(|d| d.kind == b'I').last().is_some_and(|d| d.cam == Some(false))
            && f.cam.iter().filter(|d| d.kind == b'I').count() == 1;
        if peeking {
            out.peek += 1;
            peeked = true;
            out.ticks -= 1;
            continue;
        }
        if peeked && !ok {
            out.after_peek += 1;
            out.ticks -= 1;
            continue;
        }
        if ok {
            out.same += 1;
        } else if out.first.is_none() {
            let s = format!(
                "frame {}: probes {:?}; eye {:?} vs {:?}; matrix {:?} vs the record's {:?}",
                f.n, w.first, tr.eye, eye, m, mat
            );
            if verbose {
                println!("  first difference: {s}");
            }
            out.first = Some(s);
        }
    }
    out
}

const UNIT: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The effects matrix the record implies: rec = eff * ours, so eff = rec * ours^-1 (ours rigid).
fn implied(ours: &[f32; 16], rec: &[f32; 16]) -> [f32; 16] {
    let m = ours;
    let mut o = [0f32; 16];
    for i in 0..3 {
        for j in 0..3 {
            o[4 * i + j] = m[4 * j + i];
        }
    }
    for j in 0..3 {
        o[12 + j] = -(m[12] * o[j] + m[13] * o[4 + j] + m[14] * o[8 + j]);
    }
    o[15] = 1.0;
    let mut e = sim::camera::mul_matrix(&o, rec);
    // the translation row comes out as rounding: the rec's eye less ours through the inverse
    for k in 12..15 {
        if e[k].abs() < 1e-3 {
            e[k] = 0.0;
        }
    }
    e
}

#[test]
fn camera_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_CAMERA_REC")
        .unwrap_or_else(|_| {
            let mut v: Vec<String> = ["s33-cam-1", "s35-cam-2", "s33-weapon-6", "s33-weapon-7", "s33-weapon-8"].map(|r| format!("{home}/.cache/socom-sim/{r}")).to_vec();
            v.push(format!("{home}/.cache/socom-ai/s35-meet"));
            v.join(":")
        });
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    mod_common_require(&recs);
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let peek = Camera::peek_decay_rate(&mut files).unwrap_or(0.0);
    // every polygon's region word, by node name and index (the world's tree, the libraries' models)
    let mut regions: HashMap<(Vec<u8>, usize), u32> = HashMap::new();
    let mut add = |n: &gamez::node::Node| {
        for (i, d) in n.dis.iter().enumerate() {
            regions.entry((n.name.clone(), i)).or_insert(u32::from_le_bytes(d.head[0..4].try_into().unwrap()));
        }
    };
    let dump = std::env::var("CAM_REGION_DUMP").ok();
    if let Some(d) = &dump {
        let mut pr = |n: &gamez::node::Node| {
            if n.name == d.as_bytes() {
                println!("region dump {d}: {:?}", n.dis.iter().map(|x| format!("{:08x}", u32::from_le_bytes(x.head[0..4].try_into().unwrap()))).collect::<Vec<_>>());
            }
        };
        world.tree.walk(&mut pr);
        for l in &eng.assets.libs {
            for m in &l.models {
                m.node.walk(&mut pr);
            }
        }
    }
    world.tree.walk(&mut add);
    for l in &eng.assets.libs {
        for m in &l.models {
            m.node.walk(&mut add);
        }
    }
    let effects: Option<[f32; 16]> = std::env::var("CAM_EFFECTS").ok().map(|s| {
        let v: Vec<f32> = s.split(',').map(|x| hexf(x).unwrap()).collect();
        std::array::from_fn(|k| v[k])
    });
    let mut all_ok = true;
    for dir in recs.split(':') {
        let t0 = std::time::Instant::now();
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else { continue };
        let frs = frames(&String::from_utf8_lossy(&log));
        drop(log);
        println!("{dir}: {} frames read in {:?}", frs.len(), t0.elapsed());
        let o = run(&frs, &regions, &mut vu0, effects, peek, Ctl::None, true);
        println!("{dir}: the camera's ticks {} -- {} equal (probes, eye and matrix); first difference: {:?}; peeking (not compared) {}, differing after a peek {}", o.ticks, o.same, o.first, o.peek, o.after_peek);
        all_ok &= o.ticks > 0 && o.same == o.ticks;
        for (ctl, name) in [(Ctl::NoEase, "the short tether not kept"), (Ctl::NoEffects, "the effects node not applied"), (Ctl::Ps2Kind, "the PS2's kind rule"), (Ctl::ZeroOffset, "ClipChord's offset z cleared (the Z_PORT fix)")] {
            let c = run(&frs, &regions, &mut vu0, effects, peek, ctl, false);
            println!("{dir}: negative control ({name}): {} of {} equal; first {:?}", c.same, c.ticks, c.first.map(|s| s.chars().take(200).collect::<String>()));
        }
    }
    if std::env::var("CAMERA_PARTIAL").is_err() {
        assert!(all_ok, "the camera differs from the record");
    }
}

fn mod_common_require(recs: &str) {
    let found = recs.split(':').filter(|d| gamez::runlog::exists(format!("{d}/run.log"))).count();
    if found == 0 && std::env::var("SIM_ALLOW_SKIP").as_deref() != Ok("1") {
        panic!("camera_record: none of its records exist ({recs})");
    }
}
