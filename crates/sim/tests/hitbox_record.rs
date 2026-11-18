//! Lane S30: the head ray's far end and the SEALs' hit-boxes (`sim::aipose`'s pose, `sim::collide`'s
//! characters) held to the port's record with the teammates' pose lines (socom-port lane S30:
//! `SIM=2 PLAT_POSE_TRACE=2 PLAT_POSE_IDS=3,4,5 PLAT_RAND_TRACE=1 PLAT_DI_TRACE=1 tools/sim_record.sh
//! ~/.cache/socom-sim/s30-weapon-8 test/sim_weapon8.pad`; SOCOM_HITBOX_REC overrides).
//!
//! - The head ray (HandleDamageExplosive's delayed ray, buffer 64, the SEAL's node ignored): its far end
//!   `PartInSpace(m_head)` turned by `m_quat` plus `m_posW`, computed on this side's pose (the teammates':
//!   `aipose::run` free; the player's: the record's pose lines -- its own pose is `mrun`'s) at the end of
//!   the frame before the ray's walk, against the line's tip.
//! - The characters' polygons: every SEAL made (`gamez::chars::Cast::make`, character.rdr's type the PN
//!   line names), posed (each bone's node as OrientParts left it, the rifle's model in the hand) and put
//!   in the grid; every batch ray of the record that may hit characters walked with them, its hits held to
//!   the line's -- the SEALs' bones and held weapons included.
//!
//! Lane S31: the bodies are `common::chars` (shared with stun_record and proj_record); the asker's own
//! body is the decomp's rule (`common::chars`' header: a set's m_Node, and the SetActive(false) bracket
//! round every CWorld::GetIntersect(s) a SEAL asks -- `I` lines in its phase); a box DI's flags are
//! compared whole (CDI's constructor writes 0x44000000 itself: not the heap's).
//!
//! Negative controls: the head at the node's place (its far end the SEAL's place), the asker's own body
//! met, the bones' box DIs dropped (the characters' hits only), the bones' nodes unposed (the record's
//! first pose throughout), the satchel hidden, a box DI's constructor bits dropped.
mod common;
use common::chars::{self, Bodies, Disc, Opts, bits};
use sim::aipose;

#[test]
fn hitbox_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = std::env::var("SOCOM_HITBOX_REC").unwrap_or_else(|_| format!("{home}/.cache/socom-sim/s30-weapon-8"));
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    common::require_records("hitbox_record", &dir);
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let log = std::fs::read(format!("{dir}/run.log")).expect("run.log");
    let log = String::from_utf8_lossy(&log);
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let mut vu0 = sim::body::Vu0::new(&ovl.ftscore).expect("the VU0 microcode");
    let frs = chars::frames(&log);
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, "m51").flatten().expect("LoadWorld");
    let mats = sim::material::Materials::load(&mut files, "m51", world.default_material.as_deref()).expect("materials");
    let bodies = Bodies::load(Disc { files: &mut files, ovl: &ovl, vu0: &mut vu0 }, &mut eng.assets, &world, &mats, &log, &frs).expect("the bodies");
    let names = &bodies.names;
    println!("{dir}: the SEALs' names {:?}", names.iter().map(|(k, v)| (*k, String::from_utf8_lossy(v).into_owned())).collect::<Vec<_>>());
    for (id, same, n, refused) in &bodies.posed {
        println!("{dir} SEAL {id}: the pose free, stages {same:?} of {n:?}, refused {refused}");
        if std::env::var("HITBOX_PARTIAL").is_err() {
            assert!(same == n && *refused == 0, "SEAL {id}: the pose");
        }
    }
    println!("{dir}: the satchel worn (PostSetupItems: item 152/154 with rounds) {:?}", bodies.satchel);
    if std::env::var("HITBOX_PARTIAL").is_err() {
        assert!(bodies.satchel.values().all(|v| v.is_some()), "a SEAL's satchel not known from its kit");
    }
    // the head rays
    let mut n = 0;
    let mut same = 0;
    let mut ctl_same = 0;
    for (fi, f) in frs.iter().enumerate() {
        for d in &f.di {
            if d.kind != b'B' || d.set.buf != 64 {
                continue;
            }
            let Some(id) = names.iter().find(|(_, v)| Some(*v) == d.set.ignore.as_ref()).map(|(k, _)| *k) else { continue };
            // (a head ray: its SEAL's Xg this frame from the ray's tail -- the SEALs' own reaction rays are
            // buffer 64 too)
            if !f.xg.iter().any(|(i, from)| *i == id && bits(*from) == bits(d.set.tail)) {
                continue;
            }
            // the frame before the walk: its end's parts, place and quaternion
            let Some(prev) = fi.checked_sub(1).map(|i| &frs[i]) else { continue };
            let Some(parts) = bodies.ends.get(&id).and_then(|m| m.get(&prev.n)) else {
                println!("  frame {}: SEAL {id}'s head ray -- no pose at {}", f.n, prev.n);
                continue;
            };
            let Some(&(pos, quat)) = prev.seals.get(&id) else { continue };
            n += 1;
            let h = aipose::head_w(parts, &mut vu0, quat, pos).unwrap();
            if bits(h) == bits(d.set.tip) {
                same += 1;
            } else {
                println!("  frame {} SEAL {id}: head {h:?}, the ray's tip {:?}", f.n, d.set.tip);
            }
            if bits(pos) == bits(d.set.tip) {
                ctl_same += 1;
            }
        }
    }
    println!("{dir}: the head rays' far ends {same} of {n}; negative control (the SEAL's place): {ctl_same} of {n}");
    if std::env::var("HITBOX_PARTIAL").is_err() {
        assert!(n > 0 && same == n, "the head rays' far ends");
        assert!(ctl_same < n, "the negative control made no difference");
    }

    // ---- the hit-boxes ----
    let mut col = sim::collide::Collide::new(&world, &eng.assets);
    col.materials = Some(&mats);
    // (lane S31: a box DI's flags are CDI's constructor's -- tag_DI_HEAD's bit 26 and bits 28-30 = 4 --
    // and SetDIBBox's type: 0x44000003 with the material, compared whole)
    // variant 0 the model; the negative controls: 1 the asking SEAL's own node met by its own probes (no
    // SetActive(false) bracket), 2 the bones' box DIs dropped, 3 the bones unposed (each SEAL's first pose
    // throughout), 4 the satchel hidden, 5 a box DI's flags the type and material alone (no constructor bits)
    let mut results = vec![];
    for variant in 0..6u8 {
        let (mut rays, mut rays_with, mut same_rays, mut char_hits) = (0, 0, 0, 0);
        let mut first: Option<(usize, String)> = None;
        let verbose = std::env::var("HITBOX_DEBUG").ok().and_then(|v| v.parse::<u8>().ok()) == Some(variant);
        let o = Opts { unposed: variant == 3, satchel_hidden: variant == 4, no_box: variant == 2 };
        let key = |h: &sim::collide::Hit| {
            let mut k = chars::key(h);
            if variant == 5 && k.2 & 3 == 3 && (k.2 >> 2) & 0xFF == 0 {
                k.2 &= 0x0003_FFFF;
            }
            k
        };
        for (fi, f) in frs.iter().enumerate() {
            let Some(prev) = fi.checked_sub(1).map(|i| &frs[i]) else { continue };
            // the characters as a frame's end left them: a ray before the frame's entity ticks the last
            // frame's, one after them this frame's
            let build = |at: &chars::LogFrame, first: &mut Option<(usize, String)>| match bodies.nodes(at, o) {
                Ok(x) => x,
                Err(e) => {
                    first.get_or_insert((f.n, e));
                    None
                }
            };
            let (Some(early), Some(late)) = (build(prev, &mut first), build(f, &mut first)) else { continue };
            for pass in 0..2 {
                col.set_chars(if pass == 0 { early.clone() } else { late.clone() });
                for (di_k, d) in f.di.iter().enumerate() {
                    if !(d.set.ray_chars() || d.set.alt_chars()) || d.set.ty() == 4 || f.di_late[di_k] != (pass == 1) {
                        continue;
                    }
                    let chars_now = std::mem::take(&mut col.chars);
                    let world_only: Vec<_> = bodies.walk(&mut col, &mut vu0, d, f.di_s[di_k], true).iter().map(key).collect();
                    col.chars = chars_now;
                    let with: Vec<_> = bodies.walk(&mut col, &mut vu0, d, f.di_s[di_k], variant != 1).iter().map(key).collect();
                    let mut ours: Vec<_> = with.iter().filter(|k| !world_only.contains(k)).cloned().collect();
                    let mut theirs: Vec<_> = d.hits.iter().map(chars::key).filter(|k| !world_only.contains(k)).collect();
                    rays += 1;
                    if theirs.is_empty() && ours.is_empty() {
                        same_rays += 1;
                        continue;
                    }
                    rays_with += 1;
                    char_hits += theirs.len();
                    ours.sort();
                    theirs.sort();
                    if ours == theirs {
                        same_rays += 1;
                    } else {
                        if verbose {
                            let show = |v: &Vec<([u32; 3], [u32; 3], u32, Vec<u8>)>| {
                                v.iter().map(|k| (k.0.map(f32::from_bits), k.1.map(f32::from_bits), format!("{:x}", k.2), String::from_utf8_lossy(&k.3).into_owned())).collect::<Vec<_>>()
                            };
                            println!("  frame {} {} ray (ignore {:?}, s {}): ours {:?} the port's {:?}", f.n, d.kind as char, d.set.ignore.as_ref().map(|n| String::from_utf8_lossy(n).into_owned()), f.di_s[di_k], show(&ours), show(&theirs));
                        }
                        first.get_or_insert((f.n, format!("a {} ray's character hits", d.kind as char)));
                    }
                }
            }
        }
        println!(
            "{dir}{}: the character rays {same_rays} of {rays} agree ({rays_with} with character hits, {char_hits} hits); first {first:?}",
            [
                "",
                " (negative control: the asker's own body met)",
                " (negative control: the bones' box DIs dropped)",
                " (negative control: the bones unposed)",
                " (negative control: the satchel hidden)",
                " (negative control: a box DI's constructor bits dropped)"
            ][variant as usize]
        );
        results.push((rays, same_rays, rays_with));
    }
    if std::env::var("HITBOX_PARTIAL").is_err() {
        let (n, same, with) = results[0];
        assert!(with > 0 && same == n, "the characters' hits");
        for (k, r) in results.iter().enumerate().skip(1) {
            assert!(r.1 < r.0, "negative control {k} made no difference");
        }
    }
}
