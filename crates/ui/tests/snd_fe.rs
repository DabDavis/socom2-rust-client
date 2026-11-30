//! (lane snd5) The front end's sound against the port's record of the same run (`ui::sound_rec`):
//! every 989SND call the port's front end made (but its disc reads), in order, with its words and
//! result, by the record frame it falls in; and the mix, sample for sample, against the port's
//! `PLAT_SND_WAV` up to the mission's load. The record (game-derived: never in a repository) is
//! `SND_FE_REC` (default `~/.cache/socom-snd5/shoot-z`: `fe.log` and `port.wav`, its README there);
//! skipped when absent.

#[test]
fn front_end_sound_equals_the_ports() {
    let dir = std::env::var("SND_FE_REC").unwrap_or_else(|_| format!("{}/.cache/socom-snd5/shoot-z", std::env::var("HOME").unwrap_or_default()));
    let Ok(log) = std::fs::read_to_string(format!("{dir}/fe.log")) else {
        eprintln!("SKIP: no record at {dir}");
        return;
    };
    let Some(_) = oracle::disc() else {
        eprintln!("SKIP: no disc");
        return;
    };
    let mission = std::fs::read_to_string(format!("{dir}/snd.trace")).ok();
    let r = ui::sound_rec::run(&log, mission.as_deref(), &|| oracle::disc().map(gamez::files::Files::new));
    eprint!("{}", r.text);
    assert!(r.port_calls > 1000, "a front end's worth of calls");
    assert_eq!((r.equal, r.calls), (r.port_calls, r.port_calls), "the calls");
    if let Ok(p) = std::fs::read(format!("{dir}/port.wav")) {
        let port: Vec<i16> = p[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let n = r.samples.len();
        assert!(n > 4_000_000 * 2 && port.len() >= n);
        let first = (0..n).find(|&i| port[i] != r.samples[i]);
        assert_eq!(first, None, "the mix differs from the port's at sample {first:?}");
        eprintln!("WAV: {} frames equal", n / 2);
    }
    if r.mission.0 > 0 {
        assert_eq!((r.mission.2, r.mission.1), (r.mission.0, r.mission.0), "the mission's start");
    }
}
