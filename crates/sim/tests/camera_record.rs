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
use sim::camera::Camera;
use sim::camera_rec::{frames, run, Ctl};
use sim::record::hexf;
use std::collections::HashMap;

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
        let o = run(&frs, &regions, &mut vu0, &|_| effects, peek, Ctl::None, true);
        println!("{dir}: the camera's ticks {} -- {} equal (probes, eye and matrix); first difference: {:?}; peeking (not compared) {}, differing after a peek {}", o.ticks, o.same, o.first, o.peek, o.after_peek);
        all_ok &= o.ticks > 0 && o.same == o.ticks;
        for (ctl, name) in [(Ctl::NoEase, "the short tether not kept"), (Ctl::NoEffects, "the effects node not applied"), (Ctl::Ps2Kind, "the PS2's kind rule"), (Ctl::ZeroOffset, "ClipChord's offset z cleared (the Z_PORT fix)")] {
            let c = run(&frs, &regions, &mut vu0, &|_| effects, peek, ctl, false);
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
