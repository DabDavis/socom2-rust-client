//! The mix to the host's audio device (feature `output`: cpal, ALSA on Linux).
//!
//! The server mixes on the game's clock (a field's 800.8 samples at each vertical blank); the device
//! pulls on its own. Between them a queue: [`Output::push`] appends the field's samples, the device's
//! callback takes them, silence when the queue runs dry (an underrun is counted, never stretched).
//! [`Output::queued`] lets a caller pace itself on the device (keep a few fields queued).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub struct Output {
    queue: Arc<Mutex<VecDeque<i16>>>,
    underruns: Arc<AtomicU64>,
    _stream: cpal::Stream,
    channels: usize,
}

impl Output {
    /// The default output device at 48 kHz (the SPU2's rate; the device's channels beyond two get
    /// silence).
    pub fn open() -> Result<Output, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("no audio output device")?;
        let def = device.default_output_config().map_err(|e| e.to_string())?;
        let channels = def.channels().max(2) as usize;
        let config = cpal::StreamConfig {
            channels: channels as u16,
            sample_rate: cpal::SampleRate(48000),
            buffer_size: cpal::BufferSize::Default,
        };
        let queue: Arc<Mutex<VecDeque<i16>>> = Arc::default();
        let underruns = Arc::new(AtomicU64::new(0));
        let (q, u) = (queue.clone(), underruns.clone());
        let stream = device
            .build_output_stream::<f32, _, _>(
                &config,
                move |data, _| {
                    let mut q = q.lock().unwrap();
                    let mut short = false;
                    for frame in data.chunks_mut(channels) {
                        let (l, r) = match (q.pop_front(), q.pop_front()) {
                            (Some(l), Some(r)) => (l, r),
                            _ => {
                                short = true;
                                (0, 0)
                            }
                        };
                        frame.fill(0.0);
                        frame[0] = l as f32 / 32768.0;
                        frame[1] = r as f32 / 32768.0;
                    }
                    if short {
                        u.fetch_add(1, Ordering::Relaxed);
                    }
                },
                |e| eprintln!("[snd] audio output: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Output { queue, underruns, _stream: stream, channels })
    }

    /// Appends stereo frames (L R pairs).
    pub fn push(&self, samples: &[i16]) {
        self.queue.lock().unwrap().extend(samples.iter().copied());
    }

    /// Stereo frames waiting for the device.
    pub fn queued(&self) -> usize {
        self.queue.lock().unwrap().len() / 2
    }

    /// Device callbacks that found the queue short.
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    pub fn channels(&self) -> usize {
        self.channels
    }
}
