//! Lane sense2: CSealCtrlAi::OnSetTargetVisible's flags and sighting time ([`sim::seen`]) held to the
//! port's `[ai] <id> W 1 ... sx ...` / `Wx ... u20 ...` pairs (socom-port lane sense2's trace:
//! `PLAT_SN_TRACE=1 PLAT_AI_TRACE=1 PLAT_RAND_TRACE=1 SIM=2 HANDOFF=1 NORAND=1 tools/sim_record.sh OUT
//! test/sim_ai_meet6.pad`). SOCOM_SEEN_RECS (default ~/.cache/socom-sense/sn2-meet6{E,F}).
mod common;
use sim::record::hexf;
use sim::{airand, seen, target};

fn recs() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::env::var("SOCOM_SEEN_RECS").unwrap_or_else(|_| ["sn2-meet6E", "sn2-meet6F"].map(|r| format!("{home}/.cache/socom-sense/{r}")).join(":"))
}

fn after<'a>(t: &'a [&'a str], k: &str) -> Option<&'a [&'a str]> {
    let i = t.iter().position(|x| *x == k)?;
    Some(&t[i + 1..])
}

#[test]
fn seen_record() {
    let recs = recs();
    common::require_records("seen_record", &recs);
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let mut open: std::collections::HashMap<u32, (airand::ReactIn, seen::SeenIn)> = Default::default();
        // [flags, unk20, the 0x400 mark, 0x800], (agree, of); controls: target_delay ignored, the rush ignored
        let mut n = [[0usize; 2]; 4];
        let mut neg = [0usize; 2];
        let mut aim_fed = 0usize;
        let mut changed = 0usize;
        let mut first = vec![];
        let mut frame = 0usize;
        let mut by_react: std::collections::BTreeMap<String, usize> = Default::default();
        // lane ai25: the own target's flags func_0060A6A0 copied (ours: `copied`; the old reading: the entry's after
        // the aim bit) against the NEXT W line's `tg` flags for the same AI and target -- [agree, of, old agrees,
        // of which 0x800 differs between the two readings]
        let mut pend: std::collections::HashMap<u32, (u32, u32, u32)> = Default::default();
        let mut own = [0usize; 4];
        for line in log.lines() {
            if let Some(rest) = line.strip_prefix("[sim] F ") {
                frame = rest.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(frame);
                continue;
            }
            let Some(rest) = line.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match t.get(1) {
                Some(&"W") if t.get(2) == Some(&"1") => {
                    if let (Some((ent, ours, old)), Some(tg)) = (pend.remove(&id), after(&t, "tg").and_then(target::Tg::parse)) {
                        // a held target only (entity 0: none held -- the not-seen arm's copy with no target)
                        if tg.ent == ent && ent != 0 {
                            own[1] += 1;
                            own[0] += (tg.flags & 0x800 == ours & 0x800) as usize;
                            own[2] += (tg.flags & 0x800 == old & 0x800) as usize;
                            own[3] += ((ours ^ old) & 0x800 != 0) as usize;
                            if tg.flags & 0x800 != ours & 0x800 && std::env::var("AI25_OWN").is_ok() {
                                println!("  own f{frame} {id}->{ent} ours {ours:x} old {old:x} rec {:x} | {rest}", tg.flags);
                            }
                        }
                    }
                    let p = (|| {
                        let r = airand::ReactIn {
                            ent: t.get(3)?.parse().ok()?,
                            visible: *t.get(4)? == "1",
                            flags: u32::from_str_radix(after(&t, "fl")?.first()?, 16).ok()?,
                            dist_sq: hexf(after(&t, "ds")?.first()?)?,
                            aware: after(&t, "aw")?.first()?.parse().ok()?,
                            navy: *after(&t, "nv")?.first()? == "1",
                            clock: hexf(after(&t, "ck")?.first()?)?,
                            tg: target::Tg::parse(after(&t, "tg")?)?,
                        };
                        let x = after(&t, "sx")?;
                        let s = seen::SeenIn {
                            fresh: *x.first()? == "1",
                            friendly: *x.get(1)? == "1",
                            seal: *x.get(2)? == "1",
                            rushing: *x.get(3)? == "1",
                            weapon_state: x.get(4)?.parse().ok()?,
                            unk20: hexf(x.get(5)?)?,
                            target_delay: hexf(x.get(6)?)?,
                            current: r.tg.ent == r.ent,
                            sound64: false,
                            aim_bit: None,
                        };
                        Some((r, s))
                    })();
                    if let Some(p) = p {
                        open.insert(id, p);
                    }
                }
                Some(&"Wx") => {
                    let Some((r, mut s)) = open.remove(&id) else { continue };
                    let Some(fl) = after(&t, "fl").and_then(|x| u32::from_str_radix(x.first()?, 16).ok()) else { continue };
                    let Some(u20) = after(&t, "u20").and_then(|x| hexf(x.first()?)) else { continue };
                    // bit 1 is the ray's (diNonVolCount: func_0060B120's walk; not on the line): taken
                    s.fresh = fl & 2 != 0;
                    // the aim bit (m_aimBits, not traced) fed from the answer where func_0060A6A0 runs
                    let probe = seen::on_visible(&r, &s, || false);
                    if probe.own_update {
                        s.aim_bit = Some(fl & 0x800 != 0);
                        aim_fed += 1;
                    }
                    let o = seen::on_visible(&r, &s, || false);
                    if o.own_update {
                        pend.insert(id, (r.ent, o.copied, o.flags));
                    } else {
                        pend.remove(&id);
                    }
                    *by_react.entry(format!("{:?}", o.react)).or_default() += 1;
                    n[0][1] += 1;
                    if o.flags == fl {
                        n[0][0] += 1;
                    } else if first.len() < 6 {
                        first.push(format!("f{frame} {id}->{} vis {} fl {:x} -> {fl:x} ours {:x}", r.ent, r.visible, r.flags, o.flags));
                    }
                    n[1][1] += 1;
                    if o.unk20.to_bits() == u20.to_bits() {
                        n[1][0] += 1;
                    }
                    if (r.flags ^ fl) & 0x300 != 0 {
                        changed += 1;
                    }
                    if (r.flags ^ fl) & 0x400 != 0 {
                        n[2][1] += 1;
                        if (o.flags ^ fl) & 0x400 == 0 {
                            n[2][0] += 1;
                        }
                    }
                    if (r.flags ^ fl) & 0x800 != 0 {
                        n[3][1] += 1;
                        if (o.flags ^ fl) & 0x800 == 0 {
                            n[3][0] += 1;
                        }
                    }
                    if seen::on_visible(&r, &seen::SeenIn { target_delay: 0.0, ..s }, || false).flags != fl {
                        neg[0] += 1;
                    }
                    if seen::on_visible(&r, &seen::SeenIn { rushing: !s.rushing, ..s }, || false).flags != fl {
                        neg[1] += 1;
                    }
                }
                _ => {}
            }
        }
        println!(
            "{dir}: OnSetTargetVisible flags {}/{}, m_unk20 {}/{}, 0x400 changes {}/{}, 0x800 changes {}/{}; react {by_react:?}; controls: target_delay 0 {} differ, the rush flipped {} differ; the aim bit fed on {aim_fed}; flag 0x100 or 0x200 changed on {changed}",
            n[0][0], n[0][1], n[1][0], n[1][1], n[2][0], n[2][1], n[3][0], n[3][1], neg[0], neg[1]
        );
        println!("{dir}: the own target's 0x800 after func_0060A6A0's copy (the next W line's tg): ours {}/{}, the entry's after the aim bit {}/{} (the readings differ on {})", own[0], own[1], own[2], own[1], own[3]);
        assert_eq!(own[0], own[1], "{dir}: the own target's copied 0x800");
        for f in &first {
            println!("  {f}");
        }
        for (i, k) in n.iter().enumerate() {
            assert_eq!(k[0], k[1], "{dir}: part {i}");
        }
        assert!(n[0][1] > 0, "{dir}: no W/Wx pairs with the sx group");
    }
}
