//! (lane gpuperf) `SOCOM_GPU_PROF=1`: GPU timestamps around every command buffer the back end submits and
//! around each draw pass, read back once a frame (`GpuGs::prof_frame`) and summed by kind; `report` prints
//! the sums per frame. Measurement only: with the variable unset nothing here runs, and with it set the
//! draws are the same (a timestamp writes no pixel) -- the extra sync a frame costs wall-clock, not output.
//!
//! What a timestamp pair covers: the GPU's time from the first command after the begin to the last before
//! the end. `queue.write_texture` / `write_buffer` staging copies run in wgpu's own encoder ahead of the
//! next submit and are NOT inside any pair: they show up as `busy span - sum of pairs` (the gap), together
//! with the GPU's idle time between submits.

use std::sync::Mutex;

/// Timestamps a frame can hold (pairs: half as many intervals).
const CAP: u32 = 4096;

pub(crate) struct Prof {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    period_ns: f64,
    st: Mutex<State>,
}

#[derive(Default)]
struct State {
    next: u32,
    kinds: Vec<&'static str>,
    /// per gs draw pass: (timestamp index, colour buffer width, psm, batches, vertices)
    passes: Vec<(u32, u32, u32, u32, u32)>,
    dropped: u64,
}

#[derive(Default)]
struct Totals {
    drains: u64,
    /// per kind: intervals, ns
    by_kind: Vec<(&'static str, u64, f64)>,
    span_ns: f64,
    sum_ns: f64,
    /// gs passes by (width, psm): passes, batches, vertices, ns
    by_target: Vec<((u32, u32), u64, u64, u64, f64)>,
    dropped: u64,
}

static TOTALS: Mutex<Option<Totals>> = Mutex::new(None);

/// (CPU side, wall-clock) per kind: calls, seconds -- the host's part of the GPU back end's waits
static CPU: Mutex<Vec<(&'static str, u64, f64)>> = Mutex::new(Vec::new());

/// Adds `secs` of host time to kind `kind` (only called when profiling).
pub(crate) fn cpu(kind: &'static str, secs: f64) {
    let mut c = CPU.lock().unwrap();
    match c.iter_mut().find(|e| e.0 == kind) {
        Some(e) => {
            e.1 += 1;
            e.2 += secs;
        }
        None => c.push((kind, 1, secs)),
    }
}

pub(crate) fn wanted() -> bool {
    std::env::var_os("SOCOM_GPU_PROF").is_some_and(|v| v != "0")
}

pub(crate) const FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

impl Prof {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Prof {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("gpuperf"),
            ty: wgpu::QueryType::Timestamp,
            count: CAP,
        });
        let size = CAP as u64 * 8;
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpuperf resolve"),
            size,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpuperf read"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Prof {
            set,
            resolve,
            read,
            period_ns: queue.get_timestamp_period() as f64,
            st: Mutex::new(State::default()),
        }
    }

    /// A begin timestamp of kind `kind` into `enc`; its index for `end`. None when the frame's set is full.
    pub(crate) fn begin(&self, enc: &mut wgpu::CommandEncoder, kind: &'static str) -> Option<u32> {
        let mut s = self.st.lock().unwrap();
        if s.next + 2 > CAP {
            s.dropped += 1;
            return None;
        }
        let i = s.next;
        s.next += 2;
        s.kinds.push(kind);
        enc.write_timestamp(&self.set, i);
        Some(i)
    }

    pub(crate) fn end(&self, enc: &mut wgpu::CommandEncoder, i: Option<u32>) {
        if let Some(i) = i {
            enc.write_timestamp(&self.set, i + 1);
        }
    }

    pub(crate) fn pass(&self, i: Option<u32>, w: u32, psm: u32, batches: u32, verts: u32) {
        if let Some(i) = i {
            self.st.lock().unwrap().passes.push((i, w, psm, batches, verts));
        }
    }

    /// Whether the set is three quarters full (time to `drain` between encoders).
    pub(crate) fn full(&self) -> bool {
        self.st.lock().unwrap().next >= CAP * 3 / 4
    }

    /// The timestamps so far read back (waits for the GPU) and added to the totals.
    pub(crate) fn drain(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut s = self.st.lock().unwrap();
        let n = s.next;
        if n == 0 {
            return;
        }
        let mut enc = device.create_command_encoder(&Default::default());
        enc.resolve_query_set(&self.set, 0..n, &self.resolve, 0);
        enc.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, n as u64 * 8);
        queue.submit([enc.finish()]);
        let slice = self.read.slice(..n as u64 * 8);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map timestamps"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let ts: Vec<u64> = bytemuck::cast_slice(&slice.get_mapped_range().expect("mapped")).to_vec();
        self.read.unmap();
        let mut g = TOTALS.lock().unwrap();
        let t = g.get_or_insert_with(Totals::default);
        t.drains += 1;
        t.dropped += s.dropped;
        let (mut lo, mut hi) = (u64::MAX, 0u64);
        for (k, &kind) in s.kinds.iter().enumerate() {
            let (a, b) = (ts[2 * k], ts[2 * k + 1]);
            lo = lo.min(a);
            hi = hi.max(b);
            let ns = b.saturating_sub(a) as f64 * self.period_ns;
            t.sum_ns += ns;
            match t.by_kind.iter_mut().find(|e| e.0 == kind) {
                Some(e) => {
                    e.1 += 1;
                    e.2 += ns;
                }
                None => t.by_kind.push((kind, 1, ns)),
            }
        }
        if hi > lo {
            t.span_ns += (hi - lo) as f64 * self.period_ns;
        }
        for &(i, w, psm, nb, nv) in &s.passes {
            let ns = ts[i as usize + 1].saturating_sub(ts[i as usize]) as f64 * self.period_ns;
            match t.by_target.iter_mut().find(|e| e.0 == (w, psm)) {
                Some(e) => {
                    e.1 += 1;
                    e.2 += nb as u64;
                    e.3 += nv as u64;
                    e.4 += ns;
                }
                None => t.by_target.push(((w, psm), 1, nb as u64, nv as u64, ns)),
            }
        }
        *s = State::default();
    }
}

/// The totals since the last report over `frames` frames, printed (stderr) and cleared. Nothing when nothing
/// was profiled. The busy span is summed per drain (first begin to last end of each).
pub fn report(frames: u64) {
    let Some(mut t) = TOTALS.lock().unwrap().take() else { return };
    let n = frames.max(1) as f64;
    eprintln!(
        "[gpuperf] {frames} frames ({} drains); GPU per frame: busy span {:.2} ms, inside timestamps {:.2} ms (the rest: staging copies + idle), {} intervals dropped",
        t.drains,
        t.span_ns / n * 1e-6,
        t.sum_ns / n * 1e-6,
        t.dropped
    );
    t.by_kind.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (k, c, ns) in &t.by_kind {
        eprintln!("[gpuperf]   {k:<10} {:>8.1} a frame {:>8.3} ms", *c as f64 / n, ns / n * 1e-6);
    }
    let mut c = std::mem::take(&mut *CPU.lock().unwrap());
    c.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (k, calls, secs) in &c {
        eprintln!(
            "[gpuperf]   host {k:<16} {:>8.1} a frame {:>8.3} ms",
            *calls as f64 / n,
            secs / n * 1e3
        );
    }
    t.by_target.sort_by(|a, b| b.4.total_cmp(&a.4));
    for ((w, psm), c, nb, nv, ns) in &t.by_target {
        eprintln!(
            "[gpuperf]   draws into {w}x512 psm {psm:#04x}: {:.1} passes, {:.0} batches, {:.0} vertices, {:.3} ms a frame",
            *c as f64 / n,
            *nb as f64 / n,
            *nv as f64 / n,
            ns / n * 1e-6
        );
    }
}
