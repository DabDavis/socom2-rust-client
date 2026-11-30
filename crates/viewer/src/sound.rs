//! (lane snd5) The viewer's sound: the front end's own calls (`ui::sound`, the game's EE-side
//! sound code) going to 989SND's server (`snd::Server`), mixed as the frames run -- to the audio
//! device (`VIEW_SOUND=play`, the viewer's cargo feature `sound`: crates/snd's `output`) and/or to a
//! WAV (`VIEW_SOUND_WAV=path`: 48 kHz stereo, written when the viewer leaves the front end or
//! exits). The mix follows the frames' own clock (the sum of their dT): a live run's timing, not a
//! port record's -- the record-driven comparison with the port's `PLAT_SND_WAV` is
//! `cargo run -p ui --example fe_snd` (`ui/tests/snd_fe.rs`).
//!
//! After DEPLOY the mission's start is sent (`Sounds::mission_start`) and the mix runs on; the
//! mission's own sounds (CSnd::Play from the simulation, the jukebox's streams, the ambient
//! positions) are not wired yet.
use std::sync::{Arc, Mutex};

pub struct Audio {
    pub server: Arc<Mutex<snd::Server<iso::Iso>>>,
    #[cfg(feature = "sound")]
    out: Option<snd::output::Output>,
    wav: Option<(std::path::PathBuf, Vec<i16>)>,
    /// Seconds mixed to.
    t: f64,
    buf: Vec<i16>,
}

impl Audio {
    /// From the environment: `None` when neither `VIEW_SOUND=play` nor `VIEW_SOUND_WAV` asks.
    pub fn from_env(iso: &std::path::Path) -> Option<Audio> {
        let play = std::env::var("VIEW_SOUND").is_ok_and(|v| v == "play");
        let wav = std::env::var_os("VIEW_SOUND_WAV").map(std::path::PathBuf::from);
        if !play && wav.is_none() {
            return None;
        }
        let disc = iso::Iso::open(iso).ok()?;
        #[cfg(feature = "sound")]
        let out = if play {
            match snd::output::Output::open() {
                Ok(o) => Some(o),
                Err(e) => {
                    eprintln!("[sound] no audio device: {e}");
                    None
                }
            }
        } else {
            None
        };
        #[cfg(not(feature = "sound"))]
        if play {
            eprintln!("[sound] VIEW_SOUND=play needs the viewer built with --features sound");
        }
        Some(Audio {
            server: Arc::new(Mutex::new(snd::Server::new(disc))),
            #[cfg(feature = "sound")]
            out,
            wav: wav.map(|p| (p, Vec::new())),
            t: 0.0,
            buf: Vec::new(),
        })
    }

    /// The front end's sound over this server, booted (CSnd::Init, the tuners, the menu's banks).
    pub fn sounds(&self, iso: &std::path::Path) -> Option<ui::sound::Sounds> {
        let mut files = iso::Iso::open(iso).ok().map(gamez::files::Files::new)?;
        let mut s = ui::sound::Sounds::new(Box::new(self.server.clone()), &mut files);
        s.boot();
        Some(s)
    }

    /// The mix advanced by `dt` seconds: to the device (paced by it: a tenth of a second queued at
    /// most) and the WAV.
    pub fn advance(&mut self, dt: f32) {
        self.t += dt as f64;
        let target = (self.t * 48000.0) as u64;
        self.buf.clear();
        self.server.lock().unwrap().mix_to(target, &mut self.buf);
        #[cfg(feature = "sound")]
        if let Some(o) = &self.out {
            let mut n = 0;
            while o.queued() > 4800 && n < 100 {
                std::thread::sleep(std::time::Duration::from_millis(1));
                n += 1;
            }
            o.push(&self.buf);
        }
        if let Some((_, w)) = &mut self.wav {
            w.extend_from_slice(&self.buf);
        }
    }

    /// The WAV written (when asked for), as far as mixed.
    pub fn write_wav(&self) {
        let Some((path, s)) = &self.wav else { return };
        use std::io::Write;
        let Ok(f) = std::fs::File::create(path) else {
            eprintln!("[sound] cannot write {}", path.display());
            return;
        };
        let mut f = std::io::BufWriter::new(f);
        let data = (s.len() * 2) as u32;
        let mut hdr = Vec::with_capacity(44);
        hdr.extend_from_slice(b"RIFF");
        hdr.extend_from_slice(&(data + 36).to_le_bytes());
        hdr.extend_from_slice(b"WAVEfmt ");
        for v in [16u32, 0x0002_0001, 48000, 192000, 0x0010_0004] {
            hdr.extend_from_slice(&v.to_le_bytes());
        }
        hdr.extend_from_slice(b"data");
        hdr.extend_from_slice(&data.to_le_bytes());
        let _ = f.write_all(&hdr);
        for v in s {
            let _ = f.write_all(&v.to_le_bytes());
        }
        eprintln!("[sound] wrote {} ({:.1} s)", path.display(), s.len() as f64 / 96000.0);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.write_wav();
    }
}
