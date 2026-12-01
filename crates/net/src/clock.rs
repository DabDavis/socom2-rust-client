//! (lane n13) The network's clock as the port runs it: socom-port's virtual clock (platform/stubs.c, `PLAT_VCLOCK`
//! with the virtual LAN), the EE's COP0 Count made of it (platform/vu0.c), RT's base stamp over the Count
//! (rt_time_platform.c, rt_time.c) and DME's net time over RT's milliseconds (dmelocal.c's `func_0061BEE8`).
//!
//! The port's virtual clock moves by a field ([`FIELD_NS`]) at each vertical blank and each field kernel.c's alarm
//! sleep passes, by [`READ_NS`] at each read of a timer or COP0 Count the MAIN thread makes (another thread's reads
//! do not move it on the virtual LAN), and by [`SPIN_NS`] at each `z_ee_spin_wait` turn. Nothing else moves it.
//! RT's time is a function of the Count at each of its reads, so everything DME stamps with `CurrentNetTime` is a
//! function of where those reads fall on the virtual clock: [`Rt`] holds RT's own arithmetic exactly (the float
//! microseconds included), [`Clock`] the virtual clock a model moves.

/// One NTSC field on the virtual clock: `1000000000LL * 1001 / 60000` (integer).
pub const FIELD_NS: i64 = 1_000_000_000 * 1001 / 60000;
/// A main-thread read of a timer or COP0 Count (`PLAT_VCLOCK_READ_NS`'s default).
pub const READ_NS: i64 = 1000;
/// A `z_ee_spin_wait` turn.
pub const SPIN_NS: i64 = 100_000;

/// COP0 Count at virtual nanoseconds `ns` (vu0.c's `z_ee_cop0_count`: 294,912,000 a second, the second and the
/// nanoseconds converted apart, wrapping at 2^32).
pub fn cop0_count(ns: i64) -> u32 {
    let (s, n) = ((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u64);
    (s.wrapping_mul(294_912_000).wrapping_add(n * 294_912 / 1_000_000)) as u32
}

/// RT's clock (rt_time_platform.c's `gBaseTimeStamp`, rt_time.c's base `data_00676428`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rt {
    /// `data_00656020`: the platform's stamp initialised.
    pub init: bool,
    secs: u32,
    cycles: u32,
    usecs: u32,
    last: u32,
    /// `gbBaseTimeInitialized` and the base stamp.
    base: Option<(u32, u32)>,
}

impl Rt {
    /// `rt_time_platform_init`: the platform stamp started at a read's Count (the first read RT makes).
    pub fn new(count: u32) -> Self {
        Rt { init: true, last: count, ..Default::default() }
    }

    /// `rt_time_platform_update_base` at a read's Count (every stamp RT takes): the 32-bit difference added -- a gap
    /// of more than 2^32 cycles (14.6 s) loses whole wraps, as on the console -- whole seconds carried while the
    /// cycles are MORE than a second's, the microseconds `(float)cycles * 0.003390842f`. Answers (secs, usecs).
    pub fn update(&mut self, count: u32) -> (u32, u32) {
        let delta = count.wrapping_sub(self.last);
        self.last = count;
        if delta != 0 {
            self.cycles = self.cycles.wrapping_add(delta);
            while self.cycles > 294_912_000 {
                self.secs = self.secs.wrapping_add(1);
                self.cycles -= 294_912_000;
            }
            self.usecs = (self.cycles as f32 * 0.003_390_842_f32) as u32;
        }
        (self.secs, self.usecs)
    }

    /// (lane n14) RT's base stamp (`None` before `rt_time_initialize`).
    pub fn base(&self) -> Option<(u32, u32)> {
        self.base
    }

    /// `rt_time_initialize`: RT's base, the stamp at this read.
    pub fn set_base(&mut self, count: u32) {
        self.base = Some(self.update(count));
    }

    /// `rt_time_get_local` (`rt_time_get_msecs`) at a read: the stamp less the base (`rt_time_calc_diff`), in ms
    /// (`secs * 1000 + usecs / 1000`). `None` before the base is taken.
    pub fn local(&mut self, count: u32) -> Option<u32> {
        let now = self.update(count);
        let (s, u) = calc_diff(self.base?, now);
        Some(s.wrapping_mul(1000).wrapping_add(u / 1000))
    }
}

/// rt_time.c's `rt_time_calc_diff` (SOCOM II's: an end before the start is a zero difference).
pub fn calc_diff(start: (u32, u32), end: (u32, u32)) -> (u32, u32) {
    if start.0 == end.0 {
        if start.1 > end.1 { (0, 0) } else { (0, end.1 - start.1) }
    } else if start.0 < end.0 {
        if end.1 < start.1 {
            (end.0 - start.0 - 1, 1_000_000 - (start.1 - end.1))
        } else {
            (end.0 - start.0, end.1 - start.1)
        }
    } else {
        (0, 0)
    }
}

/// DME's net time (`CurrentNetTime`, dmelocal.c): NetInitialize's `NetResetTime(0)`, then each NetUpdate
/// (`func_0061BEE8`) adds its tNow (`rt_time_get_local`, the second of its four local reads) less the last
/// (`data_006511C0`, 0 at start: the first update's net time IS its local time). JoinAccept (`dmemessage.c:749`) and
/// the session master's ping answers (`func_00619138`: half the round trip a delay sample, the time re-based to the
/// master's plus the delay unless the delays' median is shorter) set it outright.
#[derive(Clone, Debug, PartialEq)]
pub struct NetTime {
    pub current: i32,
    last: u32,
    /// `DmeDelayRecord`'s ring (the master's client): `anDelay[100]`, `nNext`, `nCount`.
    delays: Vec<u32>,
    next: usize,
    count: usize,
}

impl Default for NetTime {
    fn default() -> Self {
        NetTime { current: 0, last: 0, delays: vec![0; 100], next: 0, count: 0 }
    }
}

impl NetTime {
    /// A NetUpdate's clock step at its tNow (a local time, ms).
    pub fn update(&mut self, tnow: u32) {
        self.current = self.current.wrapping_add(tnow.wrapping_sub(self.last) as i32);
        self.last = tnow;
    }

    /// `NetResetTime`.
    pub fn reset(&mut self, t: i32) {
        self.current = t;
    }

    /// `func_00619138` on the session master's answer (status 0, `nRemoteTime` nonzero): half the round trip into
    /// the ring, the median (`func_00614380`: the sorted ring's `nCount / 20`th, at least the 1st) against it.
    pub fn master_ping(&mut self, round_trip: u32, remote: i32) {
        let delay = round_trip / 2;
        self.delays[self.next] = delay;
        self.next += 1;
        if self.count < 100 {
            self.count += 1;
        }
        if remote != 0 {
            let mut d = self.delays.clone();
            // func_00614380's bubble sort runs over the first nCount entries only
            d[..self.count].sort_unstable();
            let median = d[(self.count / 20).max(1)];
            if median >= delay {
                self.reset(remote.wrapping_add(delay as i32));
            }
        }
        if self.next >= 100 {
            self.next = 0;
        }
    }
}

/// The virtual clock as a model moves it (the main thread's view).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub ns: i64,
}

impl Clock {
    /// A vertical blank (or a field the alarm sleep passes).
    pub fn field(&mut self) {
        self.ns += FIELD_NS;
    }
    /// A main-thread read of a timer: the clock moved, then read.
    pub fn timer_read(&mut self) -> i64 {
        self.ns += READ_NS;
        self.ns
    }
    /// A main-thread read of COP0 Count: the clock moved, then converted.
    pub fn cop0(&mut self) -> u32 {
        self.ns += READ_NS;
        cop0_count(self.ns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_and_stamp() {
        assert_eq!(FIELD_NS, 16_683_333);
        assert_eq!(cop0_count(1_000_000_000), 294_912_000);
        assert_eq!(cop0_count(1_000), 294);
        // a stamp over one second and a bit: the float microseconds RT keeps
        let mut rt = Rt::new(0);
        rt.set_base(0);
        assert_eq!(rt.update(294_912_000 + 2_949_120), (1, (2_949_120f32 * 0.003_390_842_f32) as u32));
        assert_eq!(rt.local(294_912_000 + 2_949_120), Some(1010));
        assert_eq!(calc_diff((1, 500), (2, 100)), (0, 999_600));
    }
}
