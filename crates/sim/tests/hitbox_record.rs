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
//!
//! Lane S33: the records s33-weapon-8, s33-weapon-6 and s33-cam-1 (socom-port lane S33: the same command, the pads
//! test/sim_weapon8.pad, sim_weapon6.pad, sim_cam_wall.pad), each control held over them together. Every SEAL's kit
//! as PostSetupItems left it (`[sim] Wk`): the satchel computed from it (`sim::kit::mp_bomb_gear`) against the
//! Satchel node's flag the line carries, all 37 SEALs (controls: the rounds not read, the MP bomb alone, every kit
//! shown). The player's shot check (CheckDIShoot, the `Ac`..`AC` bracket) switches his own node off though asked
//! outside his phase (control 7: s33-weapon-6's prone stretch, from 2236); the camera's chord and feelers (the `[di]`
//! `c` group) switch the followed SEAL off (control 6: no record's camera probe comes within reach of his body --
//! reported, not asserted).
//!
//! Lane S35: s35-cam-2 (socom-port lane S35: the same command, test/sim_cam_look.pad -- the look held full down and up,
//! standing, crouched and prone, and walked looking down). GetThirdPersonCamPos asks CAppCamera::ClipChord only with the
//! look pitched past vec.y 0.625 (the offset's z under CamRotZ_mounted): its one I chord from over the skeleton root 8 back
//! along the SEAL's z runs through his own body. No s33 record pitched that far (every camera line ClipCameraChord's, one I
//! and four B); s35-cam-2 asks it 545 times, and control 6 (the followed SEAL left on) bites there (19 rays, first
//! frame 1684): asserted now with the others.
//!
//! Lane S35: ~/.cache/socom-ai/s35-meet (socom-port lane S35: s30-meet's command with `PLAT_POSE_IDS=3,4,5,6,7,23`,
//! test/sim_ai_meet6.pad): the walkers' kits traced (their satchels computed: hidden), the teammates posed with them
//! and walker 23 (whose body the teammates' shots meet at 3322 and 3329). The frames a SEAL's pose does not tick
//! (asleep, dead: no q line) carry its parts (`common::chars`), each held to its d line (control: the record's first
//! pose). A walker's weapon dropped at death (its part's node handed to the pickup: `aipose::run`'s nodes_dropped)
//! leaves the hand empty (`aipose::char_node`): before, the frame's bodies were refused from walker 6's death on
//! (1634). With both: 57,507 rays of s35-meet walked (25,902 before), 64 with character hits (179 hits), every one
//! equal. Control 8 (the dropped weapon kept in the hand, at the hand part's place) differs on no record: unexercised,
//! reported.
mod common;
use common::chars::{self, Bodies, Disc, Opts, bits};
use sim::aipose;

#[test]
fn hitbox_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    // (lane S33: s33-weapon-8, s33-weapon-6 -- its prone stretch puts the player's arm in his own shot check's
    // ray -- and s33-cam-1, the player backed into a wall and the teammates about him; SOCOM_HITBOX_REC a colon
    // list)
    let recs = std::env::var("SOCOM_HITBOX_REC")
        .unwrap_or_else(|_| {
            let mut v: Vec<String> = ["s33-weapon-8", "s33-weapon-6", "s33-cam-1", "s35-cam-2"].map(|r| format!("{home}/.cache/socom-sim/{r}")).to_vec();
            // (lane S35: the AI meet with every SEAL near it posed -- the walkers' kits traced, their bodies shot)
            v.push(format!("{home}/.cache/socom-ai/s35-meet"));
            v.join(":")
        });
    if oracle::disc().is_none() {
        println!("SKIP: no disc");
        return;
    }
    common::require_records("hitbox_record", &recs);
    let mut bit = [false; 9];
    for dir in recs.split(':') {
        if !gamez::runlog::exists(format!("{dir}/run.log")) {
            panic!("{dir}: no run.log");
        }
        for (k, b) in one(dir).into_iter().enumerate() {
            bit[k] |= b;
        }
    }
    // every control must bite on one record at least (lane S35: 6 too -- s35-cam-2's look pitched full down asks
    // ClipChord, whose chord runs through the followed SEAL's body; on the s33 records no camera probe reached him)
    println!("the negative controls biting on some record: {bit:?}");
    if std::env::var("HITBOX_PARTIAL").is_err() {
        for (k, b) in bit.iter().enumerate().skip(1) {
            // (lane S35: but 8 -- no record's ray passes where a walker's dropped weapon would have stayed: reported)
            assert!(*b || k == 8, "negative control {k} made no difference on any record");
        }
    }
}

/// One record's checks; whether each variant's control differed.
fn one(dir: &str) -> Vec<bool> {
    let disc = oracle::disc().unwrap();
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with("/m51.zdb"))
        .expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let log = gamez::runlog::read(format!("{dir}/run.log")).expect("run.log");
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
        // (lane S35, open: s35-meet's walker 23 -- its rifle part on the frames an anim's overlay fades in or out,
        // 1401-1404 and 1571-1589: the overlay's own frame and fraction (ACTIVE_ANIM::m_ffrac, m_frame) are not traced
        // and this side's Synch to the anim's fraction is not the port's there; every other part and stage equal. Its
        // bodies' rays all agree -- no ray meets the rifle on those frames. Reported, not asserted)
        // (lane combat) the same walker 23 on cb-shoot-1/-3 (the meet's run with the player firing): its rifle part on
        // 25 frames, every ray agreeing -- reported, not asserted, as on s35-meet
        let open = (dir.ends_with("/s35-meet") || dir.contains("/socom-combat/cb-shoot")) && *id == 23;
        if std::env::var("HITBOX_PARTIAL").is_err() && !open {
            assert!(same == n && *refused == 0, "SEAL {id}: the pose");
        }
    }
    // (lane S35) the frames a posed SEAL's pose does not tick (asleep, dead): its parts carried, held to its d lines
    for (id, n, same, ctl_same, ctl_first) in &bodies.carried {
        println!("{dir} SEAL {id}: the pose carried over {n} frames without a tick, {same} equal to the d line; negative control (the record's first pose): {ctl_same} of {n}, first differs at {ctl_first:?}");
        if std::env::var("HITBOX_PARTIAL").is_err() {
            assert!(same == n, "SEAL {id}: the carried pose");
        }
    }
    println!("{dir}: the satchel worn (PostSetupItems: item 152/154 with rounds) {:?}", bodies.satchel);
    if std::env::var("HITBOX_PARTIAL").is_err() {
        assert!(bodies.satchel.values().all(|v| v.is_some()), "a SEAL's satchel not known from its kit");
    }
    // (lane S33) every SEAL's kit as PostSetupItems left it (the `[sim] Wk` lines): the satchel computed from
    // it (`sim::kit::mp_bomb_gear`) against the Satchel node's m_active the line carries -- every SEAL of
    // the mission, the AI's too; the negative controls: 1 the rounds not read, 2 the MP bomb (154) alone,
    // 3 every kit shown
    if !bodies.kits.is_empty() {
        let mut firsts = vec![];
        for ctl in 0..4u8 {
            let (mut n, mut same, mut shown) = (0, 0, 0);
            let mut first = None;
            for (id, (gear, k)) in &bodies.kits {
                if *gear < 0 {
                    continue;
                }
                n += 1;
                let ours = sim::kit::mp_bomb_gear(k, ctl);
                shown += ours as usize;
                if ours == (*gear != 0) {
                    same += 1;
                } else {
                    first.get_or_insert(*id);
                }
            }
            println!(
                "{dir}: the satchel from the SEALs' kits{}: {same} of {n} ({shown} shown), first SEAL differing {first:?} (at the mission's start, before frame 1)",
                ["", " (negative control: the rounds not read)", " (negative control: the MP bomb alone)", " (negative control: every kit shown)"][ctl as usize]
            );
            if ctl == 0 {
                assert!(n > 0 && same == n, "the satchel from the kits");
                assert!(bodies.order.iter().all(|id| bodies.kits.contains_key(id)), "a posed SEAL without its kit line");
            }
            firsts.push(first);
        }
        // (the rounds' control bites only where a kit holds the item empty: reported, not asserted)
        assert!(firsts[2].is_some() && firsts[3].is_some(), "a kit control made no difference");
    } else {
        println!("{dir}: no kit lines (a record before lane S33): the AI SEALs' satchels from their types' loadouts (fed)");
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
        // (lane S33: a record without a blast -- s33-cam-1 -- has no head ray: the bodies' rays only)
        assert!(same == n, "the head rays' far ends");
        assert!(n == 0 || ctl_same < n, "the negative control made no difference");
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
    // (lane S33) 6 the camera's probes meeting the followed SEAL (and the carried one): no switch-off; 7 the
    // player's shot check (CheckDIShoot) meeting his own body
    let mut cam_lines = 0;
    for f in &frs {
        cam_lines += f.di_cam.iter().zip(&f.di).filter(|(c, d)| c.is_some() && (d.set.ray_chars() || d.set.alt_chars())).count();
    }
    // (lane S35) ClipChord's lines apart: GetThirdPersonCamPos's one I chord through the followed SEAL (the look pitched
    // down past vec.y 0.625), not followed by ClipCameraChord's four feeler batches
    let mut chord_lines = 0;
    for f in &frs {
        for k in 0..f.di.len() {
            if f.di_cam[k].is_some() && f.di[k].kind == b'I' && !(k + 1 < f.di.len() && f.di_cam[k + 1].is_some() && f.di[k + 1].kind == b'B') {
                chord_lines += 1;
            }
        }
    }
    println!("{dir}: the camera's probes asking characters (the `c` group): {cam_lines} lines; ClipChord's {chord_lines}");
    for variant in 0..9u8 {
        let (mut rays, mut rays_with, mut same_rays, mut char_hits) = (0, 0, 0, 0);
        let mut first: Option<(usize, String)> = None;
        let verbose = std::env::var("HITBOX_DEBUG").ok().and_then(|v| v.parse::<u8>().ok()) == Some(variant);
        let o = Opts { unposed: variant == 3, satchel_hidden: variant == 4, no_box: variant == 2, satchel_ctl: 0 };
        bodies.camera_on.set(variant == 6);
        bodies.shoot_on.set(variant == 7);
        aipose::DROPPED_CTL.store(variant == 8, std::sync::atomic::Ordering::Relaxed);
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
                    let world_only: Vec<_> = bodies.walk_line(&mut col, &mut vu0, f, di_k, true).iter().map(key).collect();
                    col.chars = chars_now;
                    let with: Vec<_> = bodies.walk_line(&mut col, &mut vu0, f, di_k, variant != 1).iter().map(key).collect();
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
                " (negative control: a box DI's constructor bits dropped)",
                " (negative control: the camera's probes meet the followed SEAL)",
                " (negative control: the shot check meets the player's own body)",
                " (negative control: a dropped weapon kept in the hand)"
            ][variant as usize]
        );
        results.push((rays, same_rays, rays_with));
    }
    aipose::DROPPED_CTL.store(false, std::sync::atomic::Ordering::Relaxed);
    if std::env::var("HITBOX_PARTIAL").is_err() {
        let (n, same, with) = results[0];
        // (lane S35: s35-cam-2's rays meet no body -- the teammates stay clear of the player's look; its camera
        // chords are the record's point, through control 6)
        assert!((with > 0 || dir.ends_with("/s35-cam-2")) && same == n, "the characters' hits");
    }
    // (lane S33) whether each control bit on this record: the controls are held over the records together
    results.iter().map(|r| r.1 < r.0).collect()
}
