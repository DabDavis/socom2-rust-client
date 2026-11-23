//! Lane aibody15: func_00609530 (the response anims' pick, `sim::hold::pick_order`) held to the records' func_00571010
//! lines: every `[ai] <id> J <anim> ..` is preceded by its func_005712F0 `O` line (inside func_00571150), and the last
//! `[rand]` before that O is func_00609530's `rand() % 5` (list 0: the callouts', the shot-at state's and the event
//! state's orders all ask kind 0). The anim the pick names -- the AnimTypes static InitializeAnimNames set, read off the
//! disc -- must be the J line's. Negative controls: the draw before (`prev`) and list 3 (`kind 3`) must part.
//! SOCOM_ORDER_RECS (default: cb-shoot-1 and five AI meets; s17's records predate the O line). Records missing fail unless SIM_ALLOW_SKIP=1.
use std::io::BufRead;

#[test]
fn order_pick_record() {
    let h = std::env::var("HOME").unwrap();
    let recs = std::env::var("SOCOM_ORDER_RECS").unwrap_or_else(|_| {
        ["socom-combat/cb-shoot-1", "socom-ai/s29-meetC", "socom-ai/s37-meet", "socom-ai/s21-meetD", "socom-ai/s36-refuseC", "socom-sense/sn2-meet6E"]
            .iter()
            .map(|r| format!("{h}/.cache/{r}"))
            .collect::<Vec<_>>()
            .join(":")
    });
    let Some(disc) = oracle::disc() else {
        assert!(std::env::var_os("SIM_ALLOW_SKIP").is_some(), "no disc");
        return;
    };
    let game = disc.entries().iter().map(|e| e.path.to_ascii_lowercase()).find(|p| p.ends_with("/m51.zdb")).expect("m51.zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let motion = gamez::motion::Motion::load(&mut files, "m51").expect("the motion archives");
    let mut d2 = oracle::disc().unwrap();
    let ovl = overlay::overlays_cached(&mut d2, overlay::cache_dir().as_deref()).expect("the overlays");
    let builtin = gamez::animset::builtin_names(&|a, n| ovl.zsealetc.at(a, n).map(|b| b.to_vec())).expect("names");
    let mut sets = gamez::animset::AnimSets::load(&mut files, &builtin, &motion).expect("animset.rdr");
    let types = sim::kit::item_variants(&mut sets, &ovl.zsealetc).expect("the statics");
    let (mut n, mut same, mut prev_same, mut k3_same) = (0, 0, 0, 0);
    for rec in recs.split(':') {
        let log = format!("{rec}/run.log");
        if !gamez::runlog::exists(&log) {
            assert!(std::env::var_os("SIM_ALLOW_SKIP").is_some(), "{log} missing");
            continue;
        }
        let r = gamez::runlog::open(&log).expect("the record");
        // the last two draws, and those as they stood at each SEAL's last O line
        let (mut last, mut before) = (None::<i32>, None::<i32>);
        let mut at_o: std::collections::HashMap<u32, (Option<i32>, Option<i32>)> = Default::default();
        let (mut rn, mut rs) = (0, 0);
        for l in r.split(b'\n').map_while(Result::ok) {
            let s = String::from_utf8_lossy(&l);
            if let Some(rest) = s.strip_prefix("[rand] ") {
                if let Some(v) = rest.split_whitespace().nth(1).and_then(|x| x.parse().ok()) {
                    before = last;
                    last = Some(v);
                }
                continue;
            }
            let Some(rest) = s.strip_prefix("[ai] ") else { continue };
            let t: Vec<&str> = rest.split_whitespace().collect();
            let Some(id) = t.first().and_then(|x| x.parse::<u32>().ok()) else { continue };
            match t.get(1) {
                Some(&"O") => {
                    at_o.insert(id, (last, before));
                }
                Some(&"J") => {
                    let anim: i32 = t[2].parse().unwrap();
                    let (d, p) = at_o.get(&id).copied().unwrap_or((None, None));
                    n += 1;
                    rn += 1;
                    let pick = |v: Option<i32>, kind| v.and_then(|v| sim::hold::pick_order(&types, kind, &mut || v).ok());
                    if pick(d, 0) == Some(anim) {
                        same += 1;
                        rs += 1;
                    } else {
                        println!("{rec}: seal {id} J {anim}: the pick {:?} from {d:?}", pick(d, 0));
                    }
                    prev_same += (pick(p, 0) == Some(anim)) as usize;
                    k3_same += (pick(d, 3) == Some(anim)) as usize;
                }
                _ => {}
            }
        }
        println!("{rec}: {rs}/{rn}");
    }
    println!("func_00609530: {same}/{n} | negative controls: the draw before {prev_same}/{n}, list 3 {k3_same}/{n}");
    assert!(n > 0, "no J line met");
    assert_eq!(same, n);
    assert!(prev_same < n && k3_same < n, "a negative control held");
}
