//! A port run's sound, made by this crate's server from the run's `[snd]` trace and the disc:
//!
//! ```text
//! cargo run --release -p snd --example play -- TRACE [--wav OUT] [--from FIELD]
//! cargo run --release -p snd --features output --example play -- TRACE --play [--from FIELD]
//! ```
//!
//! `--wav` writes the 48 kHz stereo mix (equal to the port's `PLAT_SND_WAV` of the same run:
//! `tests/port.rs`); `--play` plays it on the default audio device in real time, from field
//! `--from` (the replay runs from the start regardless; only the output skips). The disc is
//! `SOCOM_ISO`.

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let trace = args.first().filter(|a| !a.starts_with("--")).expect("TRACE: a port run's [snd] lines");
    let iso_path = std::env::var("SOCOM_ISO").expect("SOCOM_ISO: the disc");
    let from: u32 = opt("--from").map_or(0, |f| f.parse().expect("--from FIELD"));
    let recs = snd::trace::parse(&std::fs::read_to_string(trace).expect("the trace")).expect("the trace parses");
    let mut server = snd::Server::new(iso::Iso::open(&iso_path).expect("the disc"));
    let play = args.iter().any(|a| a == "--play");

    if !play {
        let out = snd::replay(&mut server, &recs).expect("989SND.IRX's tables off the disc");
        if let Some(m) = &out.mismatch {
            eprintln!("note: a result differs from the trace's at field {}: {:?} -> {}", m.field, m.rec, m.got);
        }
        let skip = (snd::trace::field_sample(from) as usize * 2).min(out.samples.len());
        let s = &out.samples[skip..];
        eprintln!("{} frames ({:.1} s)", s.len() / 2, s.len() as f64 / 96000.0);
        if let Some(path) = opt("--wav") {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&path).expect("--wav OUT"));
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
            eprintln!("wrote {path}");
        }
        return;
    }
    play_live(&mut server, &recs, from);
}

#[cfg(feature = "output")]
fn play_live<D: snd::Disc>(server: &mut snd::Server<D>, recs: &[snd::trace::Rec], from: u32) {
    use snd::trace::Rec;
    let out = snd::output::Output::open().expect("an audio device");
    eprintln!("playing from field {from} ({} device channels)", out.channels());
    let mut buf = Vec::new();
    for r in recs {
        match r {
            Rec::Mix { field } => {
                buf.clear();
                server.mix_to(snd::trace::field_sample(*field), &mut buf);
                if *field < from {
                    continue;
                }
                // a tenth of a second queued at most: the device sets the pace
                while out.queued() > 4800 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                out.push(&buf);
            }
            Rec::Cmd { no, words, .. } => {
                server.command(*no, words).expect("the server");
            }
            Rec::LoadLoc { lsn, offset, .. } => {
                server.load_by_loc(*lsn, *offset).expect("the server");
            }
            Rec::LoadName { name, offset, .. } => {
                server.load_by_name(name, *offset).expect("the server");
            }
        }
    }
    while out.queued() > 0 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    eprintln!("done ({} underruns)", out.underruns());
}

#[cfg(not(feature = "output"))]
fn play_live<D: snd::Disc>(_: &mut snd::Server<D>, _: &[snd::trace::Rec], _: u32) {
    eprintln!("--play needs the audio output: build with --features output");
    std::process::exit(2);
}
