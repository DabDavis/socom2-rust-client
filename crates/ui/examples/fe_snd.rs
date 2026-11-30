//! (lane snd5) The front end's sound held to the port's: the port's record of a run with
//! `PLAT_ZANIM_TRACE=4` and `PLAT_SND_TRACE=1` (its `[fe]`, `[ui] screen` and `[snd]` lines up to the
//! mission's dlgLoad), the Rust front end replayed over it from the boot (each frame's dT and pad the
//! record's, `ui::fe::record`) with its sound (`ui::sound`: the game's EE-side calls) going to a
//! `snd::Server` -- the calls compared with the port's `[snd]` lines call for call, by the frame each
//! falls in (a frame spans fields on the port's virtual clock: a call's field is the record's
//! clock, not the front end's), and the mix written as a WAV (each call at its field: the port's
//! where the calls agree, else its frame's first) to compare with the port's `PLAT_SND_WAV`.
//!
//! ```text
//! cargo run --release -p ui --example fe_snd -- DIR [--wav OUT]
//! ```
//! DIR holds `fe.log` (`grep -a -E '^\[(fe|ui|snd)\]' run.log` up to the dlgLoad line) and,
//! optionally, `port.wav`. `SND_FE_SHOW=N` prints N calls each side around the first difference.

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = &a[1];
    let opt = |n: &str| a.iter().position(|x| x == n).and_then(|i| a.get(i + 1)).cloned();
    let log = std::fs::read_to_string(format!("{dir}/fe.log")).expect("fe.log");
    let mission = std::fs::read_to_string(format!("{dir}/snd.trace")).ok();
    let r = ui::sound_rec::run(&log, mission.as_deref(), &|| oracle::disc().map(gamez::files::Files::new));
    print!("{}", r.text);
    if let Some(out) = opt("--wav") {
        write_wav(&out, &r.samples);
        eprintln!("wrote {out}");
        if let Ok(p) = std::fs::read(format!("{dir}/port.wav")) {
            let port: Vec<i16> = p[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            let n = port.len().min(r.samples.len());
            let first = (0..n).find(|&i| port[i] != r.samples[i]);
            match first {
                None => println!("WAV: {} frames equal to the port's (of the port's {})", n / 2, port.len() / 2),
                Some(i) => println!(
                    "WAV: equal to frame {} ({:.3} s, field {:.1}), of {} compared; then port {} rust {}",
                    i / 2,
                    i as f64 / 96000.0,
                    (i / 2) as f64 / 800.8,
                    n / 2,
                    port[i],
                    r.samples[i]
                ),
            }
        }
    }
}

fn write_wav(path: &str, s: &[i16]) {
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("--wav OUT"));
    let data = (s.len() * 2) as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(data + 36).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    for v in [16u32, 0x0002_0001, 48000, 192000, 0x0010_0004] {
        f.write_all(&v.to_le_bytes()).unwrap();
    }
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for v in s {
        f.write_all(&v.to_le_bytes()).unwrap();
    }
}

