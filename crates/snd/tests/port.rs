//! The port's run replayed: its `PLAT_SND_TRACE` into [`snd::Server`], the mix against its
//! `PLAT_SND_WAV`, sample for sample (socom-port lane snd4's trace, with `V` mix points).
//!
//! The records are game-derived and live outside the repository: `SND_REC` (default
//! `~/.cache/socom-snd9/shoot`, lane snd9's re-made record: child sounds and LFOs) holds `snd.trace`
//! and `port.wav`, made by `~/.cache/socom-snd9/bin/run.sh` (README there); the disc is `SOCOM_ISO`.
//! Without either the test SKIPS (says so and passes).

use std::path::PathBuf;

fn rec_dir() -> PathBuf {
    std::env::var_os("SND_REC").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/socom-snd9/shoot")
    })
}

fn wav_samples(b: &[u8]) -> Option<Vec<i16>> {
    // the port rewrites its header every 60 fields: the data runs to the file's end
    if b.len() < 44 || &b[0..4] != b"RIFF" || &b[36..40] != b"data" {
        return None;
    }
    Some(b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

#[test]
fn replay_equals_port_wav() {
    let dir = rec_dir();
    let iso_path = std::env::var("SOCOM_ISO").unwrap_or_else(|_| "../../../SCUS-97275 (1.02).iso".into());
    let (Ok(trace), Ok(wav)) = (std::fs::read_to_string(dir.join("snd.trace")), std::fs::read(dir.join("port.wav")))
    else {
        eprintln!("SKIP: no records in {} (snd.trace, port.wav)", dir.display());
        return;
    };
    let Ok(iso) = iso::Iso::open(&iso_path) else {
        eprintln!("SKIP: no disc at {iso_path}");
        return;
    };
    let want = wav_samples(&wav).expect("port.wav is not the port's WAV");
    let recs = snd::trace::parse(&trace).expect("the trace parses");
    let mut server = snd::Server::new(iso);
    let out = snd::replay(&mut server, &recs).expect("989SND.IRX's tables off the disc");
    eprintln!("{} records, {} commands; {} samples mixed, the port's WAV {}", recs.len(), out.commands,
        out.samples.len() / 2, want.len() / 2);
    if let Some(m) = &out.mismatch {
        eprintln!("first result differing from the port's: record {} field {}: {:?} -> {}", m.index, m.field, m.rec, m.got);
    }
    let n = out.samples.len().min(want.len());
    assert!(n > 0);
    // per segment of 1000 fields: frames equal
    let seg = snd::trace::field_sample(1000) as usize;
    let mut first = None;
    let mut start = 0usize;
    while start < n / 2 {
        let end = (start + seg).min(n / 2);
        let eq = (start..end).filter(|&i| out.samples[2 * i..2 * i + 2] == want[2 * i..2 * i + 2]).count();
        let nz = (start..end).filter(|&i| want[2 * i] != 0 || want[2 * i + 1] != 0).count();
        eprintln!("frames {start}..{end} (field ~{}): {eq}/{} equal ({nz} not silent)", start as u64 * 60000 / (48000 * 1001), end - start);
        if first.is_none() {
            first = (start..end).find(|&i| out.samples[2 * i..2 * i + 2] != want[2 * i..2 * i + 2]);
        }
        start = end;
    }
    if let Some(i) = first {
        let field = (i as u64 * 60000 / (48000 * 1001)) as u32;
        // the voices sounding there: the replay again, up to the field's mix
        let cut = recs.iter().position(|r| matches!(r, snd::trace::Rec::Mix { field: f } if *f > field + 1)).unwrap_or(recs.len());
        let mut again = snd::Server::new(iso::Iso::open(&iso_path).unwrap());
        snd::replay(&mut again, &recs[..cut]).unwrap();
        again.mix_to(snd::trace::field_sample(field + 1), &mut Vec::new());
        for v in again.voices_on() {
            eprintln!("  the voices sounding at field {}'s end: {v}", field + 1);
        }
        panic!(
            "first difference at frame {i} (field {field}): replay {:?}, port {:?}",
            &out.samples[2 * i..2 * i + 2],
            &want[2 * i..2 * i + 2]
        );
    }
    assert!(out.mismatch.is_none(), "every result the port's");
    assert_eq!(out.samples.len(), want.len(), "the whole run");
}
