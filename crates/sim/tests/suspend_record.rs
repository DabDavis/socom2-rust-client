//! Lane aibody9: the suspended state's push and pop ([`sim::aitask::Ctl::push_suspended`] / `pop_suspended`,
//! SetSnoozing's PushAiState(AI_STATE_SUSPENDED, 1) and PopAiState(AI_STATE_SUSPENDED)) held to the records' main-stack
//! `[ai] <id> P` lines (socom-port lane S15: the op, the stack after, m_c / m_10): from the stack the id's last P line
//! left, our push (over the script or the follow, or an empty stack) and our pop must leave the record's stack and its
//! m_c / m_10 bit for bit. Pushes or pops over a state whose SIGNAL_2 / SIGNAL_3 is not written are counted refused.
//! Negative control (SUSP_NEG=1): the push without func_005F7470's update (the words left as before).
//! SOCOM_SUSP_RECS (colon-separated; default the socom-ai meets, socom-sense's sn5 pair and ab8-pv).
mod common;
use std::io::BufRead;

#[test]
fn suspend_record() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_SUSP_RECS").unwrap_or_else(|_| {
        let mut v: Vec<String> = ["s17-meetC", "s17-meetD", "s21-meetC", "s29-meetC", "s35-meet", "s37-meet"].iter().map(|r| format!("{home}/.cache/socom-ai/{r}")).collect();
        v.extend(["sn5-meet6A", "sn5-shoot", "ab8-pv"].iter().map(|r| format!("{home}/.cache/socom-sense/{r}")));
        v.join(":")
    });
    common::require_records("suspend_record", &recs);
    let Some(mut disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let ovl = overlay::overlays_cached(&mut disc, overlay::cache_dir().as_deref()).expect("the overlays");
    // data_0066AD00 (FindAnimKind over m51's anim sets) for func_00570F90
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(oracle::disc().unwrap());
    files.mount(Some(&game)).expect("the package");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("the anim types");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("motion.rdr");
    let sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("the anim sets");
    let c = sim::aitask::Consts::new(&ovl.zsealetc).expect("the AI constants").with_kinds(&sets);
    let neg = std::env::var("SUSP_NEG").as_deref() == Ok("1");
    let (mut pushes, mut pops, mut same, mut refused) = (0, 0, 0, 0);
    let mut failed = vec![];
    let (mut tele, mut tele_same, mut tele_failed) = (0, 0, vec![]);
    for dir in recs.split(':') {
        let Ok(mut r) = gamez::runlog::open(format!("{dir}/run.log")) else {
            println!("SKIP: {dir}");
            continue;
        };
        let mut last: std::collections::HashMap<String, Vec<i32>> = Default::default();
        let mut buf = Vec::new();
        let (mut dp, mut dq) = (0, 0);
        // (lane aibody10) each SEAL's last S line, its node's matrix at its push (BuildMTW: the last frame's place),
        // the pops whose teleport waits for the SEAL's next S line (ours, the control's: no teleport)
        let mut last_s: std::collections::HashMap<String, ([f32; 3], [f32; 3], [f32; 4])> = Default::default();
        let mut push_m: std::collections::HashMap<String, [f32; 16]> = Default::default();
        let mut tele_due: std::collections::HashMap<String, (([f32; 3], [f32; 4]), ([f32; 3], [f32; 4]))> = Default::default();
        loop {
            buf.clear();
            if r.read_until(b'\n', &mut buf).unwrap_or(0) == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&buf);
            // (lane aibody10) the SEALs' after-frame place and turn (`[sim] S <id> <n> pos .. velW .. quat ..`)
            if let Some(r) = line.trim_end().strip_prefix("[sim] S ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                let at = |k: &str, n: usize| -> Option<Vec<f32>> {
                    let i = t.iter().position(|x| *x == k)?;
                    t.get(i + 1..i + 1 + n)?.iter().map(|v| sim::record::hexf(v)).collect()
                };
                if let (Some(id), Some(pos), Some(vel), Some(q)) = (t.first(), at("pos", 3), at("velW", 3), at("quat", 4)) {
                    let s = ([pos[0], pos[1], pos[2]], [vel[0], vel[1], vel[2]], [q[0], q[1], q[2], q[3]]);
                    if let Some((ours, before)) = tele_due.remove(*id) {
                        let bits = |a: &[f32]| a.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
                        let same_as = |o: &([f32; 3], [f32; 4])| bits(&o.0) == bits(&s.0) && bits(&o.1) == bits(&s.2) && bits(&s.1) == bits(&[0.0; 3]);
                        let pick = if neg { before } else { ours };
                        if same_as(&pick) {
                            tele_same += 1;
                        } else if tele_failed.len() < 5 {
                            tele_failed.push(format!("{dir} {id}: teleport ours {:?} record {:?}", pick, s));
                        }
                    }
                    last_s.insert(id.to_string(), s);
                }
                continue;
            }
            let Some(rest) = line.trim_end().strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            if t.get(1) != Some(&"P") {
                continue;
            }
            let Some(p) = sim::stack::parse_p(&t[2..]) else { continue };
            if p.sub.is_some() || rest.contains(" sub 1 ") {
                continue;
            }
            let id = t[0].to_string();
            let before = last.get(&id).cloned().unwrap_or_default();
            last.insert(id.clone(), p.stack.clone());
            let push = p.op == '+' && p.kind == 18;
            let pop = p.op == '-' && p.kind == 18 && before.first() == Some(&18);
            if !push && !pop {
                continue;
            }
            // ours: the stack before, the script's words when it is there
            let mut k = sim::aitask::Ctl::default();
            if before.contains(&1) {
                k.push_script(Some(0));
            }
            let mut st = sim::stack::Stack { kinds: before.clone(), ..Default::default() };
            st.update(false);
            k.stack = Some(st);
            let mut m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
            if push {
                // the node's matrix as the last frame left it (m_quat's ToMatrix, m_posW)
                if let Some(s) = last_s.get(&id) {
                    gamez::chars::quat_to_matrix(&s.2, &mut m);
                    m[12..15].copy_from_slice(&s.0);
                    // BuildMTW under the world (TELE_NEG=1: the node's matrix as it is)
                    if std::env::var("TELE_NEG").as_deref() != Ok("1") {
                        m = sim::play::build_mtw_world(&m);
                    }
                    push_m.insert(id.clone(), m);
                } else {
                    push_m.remove(&id);
                }
            } else if let Some(pm) = push_m.get(&id) {
                m = *pm;
            }
            let ok = if push {
                pushes += 1;
                dp += 1;
                if neg {
                    let mut s = k.stack.clone().unwrap();
                    s.kinds.insert(0, 18);
                    k.stack = Some(s);
                    true
                } else {
                    k.push_suspended(&c, Some(false), Some((0, Some(false))), Some(m)).is_some()
                }
            } else {
                pops += 1;
                dq += 1;
                // the push first (its saves), then the pop
                let mut s = k.stack.clone().unwrap();
                s.kinds.remove(0);
                s.update(false);
                k.stack = Some(s);
                k.push_suspended(&c, Some(false), Some((0, Some(false))), Some(m)).is_some() && k.pop_suspended(&c, Some(false)).is_some()
            };
            if !ok {
                refused += 1;
                if refused <= 5 {
                    println!("  {dir} {id}: {} over {before:?} refused: {:?}", if push { "push" } else { "pop" }, k.refused);
                }
                continue;
            }
            if pop && push_m.contains_key(&id) {
                // CAiSSuspended::OnSignal(1)'s TeleportTo(&m_matrix): the body's place and turn
                let tm = k.effects.iter().find_map(|e| if let sim::aitask::Effect::Teleport(t) = e { Some(*t) } else { None });
                if let (Some(tm), Some(b)) = (tm, last_s.get(&id)) {
                    let (pos, q) = sim::play::teleport_place(&tm);
                    tele += 1;
                    tele_due.insert(id.clone(), ((pos, q.0), (b.0, b.2)));
                }
            }
            let ours = k.stack.clone().unwrap();
            let w = p.words.unwrap_or_default();
            if ours.kinds == p.stack && ours.c == w[0] && ours.m10 == w[1] {
                same += 1;
            } else if failed.len() < 5 {
                failed.push(format!("{dir} {id}: {} over {before:?}: ours {:?} c {:x} m10 {:x}, record {:?} c {:x} m10 {:x}", if push { "push" } else { "pop" }, ours.kinds, ours.c, ours.m10, p.stack, w[0], w[1]));
            }
        }
        println!("{dir}: {dp} suspended pushes, {dq} pops");
    }
    println!("suspend_record{}: {pushes} pushes, {pops} pops, {same} same, {refused} refused", if neg { " (SUSP_NEG)" } else { "" });
    for f in &failed {
        println!("  {f}");
    }
    println!("suspend_record: {tele} pops' TeleportTo (the push's node matrix known), {tele_same} as the SEAL's next S line (place, turn, velW 0)");
    for f in &tele_failed {
        println!("  {f}");
    }
    if neg {
        assert!(same < pushes + pops - refused, "the control parts nothing");
        assert!(tele == 0 || tele_same < tele, "the teleport's control parts nothing");
    } else {
        assert!(pushes + pops > 0, "no suspended push or pop in the records");
        assert_eq!(same + refused, pushes + pops);
        assert!(tele > 0, "no pop with its push's matrix");
        assert_eq!(tele_same, tele, "the teleports");
    }
}
