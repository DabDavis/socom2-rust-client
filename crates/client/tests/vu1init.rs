//! VU1's start-up made from the disc (zRndrInit's fill and two chains) against the port's own
//! VU1 and VIF1 as op 15's flag 4 snapshots them before a frame's first kick: the first request
//! after the engine's start-up and LoadWorld, each map from a fresh oracle (`VU1INIT_MAPS`,
//! default "mp1,m51"). SKIPs without the oracle or the disc.
//!
//! One word differs and is explained, not masked blindly: VIF1's `code` (the last code started).
//! Here it is the code chain's last MPG; the port's is 0, a NOP -- the start-up's FIFO kicks
//! (zVid's packets, zSysFifoKick's pad: a `cnt` tag of no data whose upper half is two NOP codes)
//! reach VIF1 after zRndrInit. With `need` 0 on both sides the word is never read again: the next
//! word VIF1 takes starts a new code (vif.c's `start`). The test asserts exactly that.

use client::vu1init::{self, Diff};

#[test]
fn start_up_agrees_with_the_ports_snapshot() {
    let Some(mut disc) = oracle::disc() else { return };
    if oracle::Oracle::open().is_none() {
        return;
    }
    let ovl = overlay::overlays(&mut disc).expect("the overlays");
    let (vif, vu) = vu1init::start(&ovl, &mut vu::NoHost).expect("the chains");
    // the negative control: the fill left out
    let mut unfilled = vu::Vu1::new();
    let mut vif2 = vu::Vif1::new();
    for seg in [vu1init::DATA_SEGMENT1, vu1init::CODE_SEGMENT1] {
        let w = vu1init::walk_chain(&vu1init::Guest { ovl: &ovl }, seg).unwrap();
        vif2.feed(&w, &mut unfilled, &mut vu::NoHost);
    }
    let maps = std::env::var("VU1INIT_MAPS").unwrap_or_else(|_| "mp1,m51".into());
    for db in maps.split(',') {
        let mut o = oracle::Oracle::open_env(&[("PLAT_VU1", "1")]).unwrap();
        let game = disc
            .entries()
            .iter()
            .map(|e| e.path.to_ascii_lowercase())
            .find(|p| p.ends_with(&format!("/{db}.zdb")))
            .expect("the map's package");
        o.package(&game);
        let (ok, _) = o.world(db).unwrap();
        assert!(ok, "{db}: op 14 refused");
        let cam = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 50.0, 0.0, 1.0];
        let t = o.render(&cam, 0.0, 4, 0, 0, 0).expect("op 15 refused");
        let s = t.vu.as_ref().expect("no VU snapshot (PLAT_VU1?)");
        let d = vu1init::compare(&vif, &vu, &s.vif, &s.regs, &s.mem, &s.micro);
        let explained = |x: &Diff| matches!(x, Diff::Vif { word: 0, theirs: 0, .. }) && vif.need == 0 && s.vif[1] == 0;
        eprintln!(
            "{db}: VIF1 {} words, VU1 157 registers, 16 KB data, 16 KB micro: {} differences, {} explained (VIF1's last code: mine {:#010x}, the port's a NOP)",
            s.vif.len(),
            d.len(),
            d.iter().filter(|x| explained(x)).count(),
            vif.code
        );
        for x in d.iter().filter(|x| !explained(x)) {
            eprintln!("  UNEXPLAINED {x:?}");
        }
        assert!(d.iter().all(explained), "{db}: the start-up differs");
        let c = vu1init::compare(&vif2, &unfilled, &s.vif, &s.regs, &s.mem, &s.micro);
        let n: usize = c.iter().map(|x| if let Diff::Mem { from, to } = x { to - from } else { 0 }).sum();
        eprintln!("  negative control (no 0xCD fill): {n} data words differ");
        assert!(n > 0, "the fill's control did not fail");
    }
}
