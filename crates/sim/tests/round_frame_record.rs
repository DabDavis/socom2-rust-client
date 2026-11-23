//! Lane pplayer13: when an AI's round lands, from the port's records (ai17-die-1, ai16-die-1, ai31-die-1, cb-die-1;
//! `SOCOM_ROUNDF_RECS` overrides, colon-separated). The scheduler's frame is `[sim] F`, its passes `[sim] a` .. `e`
//! (a SEAL's entry in each, `[sim] k<pass>`): every AI fire (`[cb] Af`, inside the shooter's CZKit::Tick) is in pass
//! d (the entities' Tick) of frame N; its ray (`[di] B 50002 40`, tail = the fire position) is registered in pass c of
//! frame N + 1 (CZProjectile::PreTick, after every SEAL's PreTick), and its impacts (`[cb] I`) and their damage
//! (`[cb] H`) come in pass e of frame N + 1 after every SEAL's entry there (the projectile's PostTick, the list's
//! last): the round lands after the SEALs' Tick of the frame after the fire. The viewer's order (`Combat::frame`'s
//! ray, `Combat::land` after the followers' tick) follows this. Control ROUNDF_NEG=1: the ray asserted in the fire's
//! frame -- must break.

fn recs() -> Vec<String> {
    let h = std::env::var("HOME").unwrap();
    std::env::var("SOCOM_ROUNDF_RECS")
        .unwrap_or_else(|_| ["ai17-die-1", "ai16-die-1", "ai31-die-1", "cb-die-1"].map(|r| format!("{h}/.cache/socom-combat/{r}")).join(":"))
        .split(':')
        .map(String::from)
        .collect()
}

#[test]
fn round_lands_after_the_seals_tick() {
    let neg = std::env::var("ROUNDF_NEG").is_ok_and(|v| v == "1");
    let (mut fires, mut matched, mut impacts, mut bad, mut unmatched) = (0, 0, 0, vec![], vec![]);
    for rec in recs() {
        let Ok(log) = gamez::runlog::read(format!("{rec}/run.log")) else {
            println!("SKIP: {rec}");
            continue;
        };
        let log = String::from_utf8_lossy(&log);
        let (mut frame, mut pass) = (0u32, ' ');
        // the open fires: (fire position, frame); the impacts' frame and whether a SEAL's entry followed one
        let mut open: Vec<(String, u32)> = vec![];
        let mut last_impact: Option<(u32, usize)> = None;
        for (ln, l) in log.lines().enumerate() {
            if let Some(r) = l.strip_prefix("[sim] F ") {
                frame = r.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
                pass = ' ';
                last_impact = None;
            } else if let Some(r) = l.strip_prefix("[sim] ") {
                let r = r.split_whitespace().next().unwrap_or("").as_bytes();
                if r.len() == 1 && (b'a'..=b'e').contains(&r[0]) {
                    pass = r[0] as char;
                    last_impact = None;
                } else if r.len() == 2 && r[0] == b'k' && (b'a'..=b'e').contains(&r[1]) {
                    if let Some((f, i)) = last_impact.take() {
                        bad.push(format!("{rec}:{i}: an impact in frame {f} before a SEAL's entry in pass {}", r[1] as char));
                    }
                }
            } else if let Some(r) = l.strip_prefix("[cb] Af ") {
                fires += 1;
                if pass != 'd' {
                    bad.push(format!("{rec}:{ln}: a fire in pass {pass:?}"));
                }
                let t: Vec<&str> = r.split_whitespace().collect();
                let fp = t.iter().position(|w| *w == "fp").map(|i| t[i + 1..i + 4].join(" "));
                if let Some(fp) = fp {
                    open.push((fp, frame));
                }
            } else if let Some(r) = l.strip_prefix("[di] B 50002 40 ") {
                let t: Vec<&str> = r.split_whitespace().collect();
                let tail = t.iter().position(|w| *w == "tail").map(|i| t[i + 1..i + 4].join(" "));
                if let Some(k) = tail.and_then(|tl| open.iter().position(|(fp, _)| *fp == tl)) {
                    let (_, f) = open.remove(k);
                    matched += 1;
                    let want = if neg { f } else { f + 1 };
                    if frame != want || pass != 'c' {
                        bad.push(format!("{rec}:{ln}: the ray of a fire in frame {f}: frame {frame} pass {pass:?}"));
                    }
                }
            } else if l.starts_with("[cb] I ") || l.starts_with("[cb] H ") {
                impacts += 1;
                if pass != 'e' {
                    bad.push(format!("{rec}:{ln}: an impact in pass {pass:?}"));
                }
                last_impact = Some((frame, ln));
            }
        }
        unmatched.extend(open.iter().map(|(_, f)| format!("{rec} frame {f}")));
    }
    println!("fires with no ray found (their tail not the fire position): {} {:?}", unmatched.len(), &unmatched[..unmatched.len().min(6)]);
    println!("{fires} AI fires, {matched} rays matched to them, {impacts} impacts / hits; {} out of order: {:?}", bad.len(), &bad[..bad.len().min(5)]);
    assert!(matched > 0, "no AI fire's ray in the records");
    if neg {
        assert!(!bad.is_empty(), "the control agreed");
    } else {
        assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(5)]);
    }
}
