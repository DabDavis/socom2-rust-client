//! The front end from boot held to the port's records (`ui::replay`): every frame's commands,
//! valves and screens, the UI variables' strings, and the Deploy outcome against the port's load.
//! The records are game-derived and live outside every repository: SOCOM_FE_RECS (a `:` list of
//! socom-port `ZANIM_TRACE=4 tools/fe_record.sh` directories), default ~/.cache/socom-fe/rec3
//! (boot to the briefing), felogic-rec7 (test/fe.pad to DEPLOY) and felogic-rec8 (test/fe_equip.pad: the loadout
//! changed, to DEPLOY) -- each one missing prints SKIP.
use ui::fe::Frontend;
use ui::fe::record::parse;

#[test]
fn records_from_boot() {
    let home = std::env::var("HOME").unwrap_or_default();
    let recs = std::env::var("SOCOM_FE_RECS")
        .unwrap_or_else(|_| ["rec3", "felogic-rec7", "felogic-rec8"].map(|r| format!("{home}/.cache/socom-fe/{r}")).join(":"));
    let Some(_) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    for dir in recs.split(':') {
        let Ok(log) = gamez::runlog::read(format!("{dir}/run.log")) else {
            println!("SKIP: {dir} (no run.log)");
            continue;
        };
        let frames = parse(&String::from_utf8_lossy(&log));
        let fe = Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
        let r = ui::replay::run(fe, &frames, "dlgIntroScreen.rdr", usize::MAX, false).expect("the boot screen");
        println!(
            "{dir}: {} of {} frames, {} of {} commands, UI variables {} of {}, deploy {:?}",
            r.frames_same, r.frames, r.cmds_same, r.cmds, r.var_same, r.var_frames, r.deploy
        );
        assert!(r.refused.is_none(), "{dir}: refused {:?}\n{}", r.refused, r.text);
        assert_eq!(r.frames_same, r.frames, "{dir}:\n{}", r.text);
        assert_eq!(r.var_same, r.var_frames, "{dir}:\n{}", r.text);
        assert_ne!(r.deploy, Some(false), "{dir}:\n{}", r.text);
    }
}
