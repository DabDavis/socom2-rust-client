//! The front end's scripts replayed against the port's record (`PLAT_ZANIM_TRACE=4`, made by
//! socom-port's `ZANIM_TRACE=4 tools/fe_record.sh OUT`): from the frame the port loaded SCREEN
//! (default dlgMenu.rdr) on, each frame run with the port's own frame time and pad (`ui::fe`),
//! and compared with the port's frame field for field -- every command CmdTick ran (anim,
//! sequence, place, type, result) in order, the valves changed, the screens loaded.
//! Usage: fe_replay REC_DIR [SCREEN] [FRAMES]   (FE_VERBOSE=1: every frame's lines)
use ui::fe::Frontend;
use ui::fe::record::parse;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[1];
    let screen = a.get(2).cloned().unwrap_or("dlgMenu.rdr".into());
    let limit: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let verbose = std::env::var("FE_VERBOSE").is_ok();
    let log = String::from_utf8_lossy(&gamez::runlog::read(format!("{dir}/run.log")).expect("run.log")).into_owned();
    let frames = parse(&log);
    let fe = Frontend::from_disc(&|| oracle::disc().map(gamez::files::Files::new)).expect("the front end's data");
    let r = ui::replay::run(fe, &frames, &screen, limit, verbose).expect("the screen's frame");
    print!("{}", r.text);
}
