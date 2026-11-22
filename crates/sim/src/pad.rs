//! `CPad::Tick`'s sticks (zin_pad.cpp): the raw bytes through the velocity test, the dead zone and
//! its stretch, the dilation, SOCOM II's power curve and slew limit, into `m_220` -- what the game
//! reads as the sticks. Every operation is f32 as the port computes it (SSE, round to nearest).

/// `CStickType` as `ReadControlFile` sets it (SOCOM II reads no file: the values are the code's).
/// `SetPreset`/`SetDeadZone`/`SetAcceleration` (the options' sliders) are not modelled: a record
/// whose sticks they changed would disagree, and says so at the first moved frame.
#[derive(Clone, Copy, Debug)]
pub struct StickType {
    pub min_stick_velocity: f32,
    pub absolute_dead_zone: f32,
    pub velocity_dead_zone: f32,
    pub value_for_constant: f32,
    pub value_for_n: f32,
    pub velocity_separate: bool,
    pub min_zero_velocity_time: f32,
    pub normalize: bool,
    pub dilate: bool,
    pub slew_on: bool,
    pub slew_k: f32,
    pub curve: [bool; 2],
}

impl StickType {
    /// (lane pplayer7) The stick as a new game's front end leaves it at the mission: ReadControlFile's,
    /// then preset 0's response (CPad::SetPreset(_, 0): the constant 0.65, the dead zone 0.3, the slew
    /// 0.75 -- the options' `stick_preset` valve 0, UISetStickPreset on the right stick, and the
    /// tuners' UI variables taking the left stick to the same three) with the left stick's power
    /// (`m_valueForN`) left at 1 -- the right's 3 is preset 0's and ReadControlFile's alike. Measured
    /// against the records' `P` lines (every record made from a new game: `tests/play_record.rs`
    /// asserts it bit for bit); a profile whose options moved the sliders differs (not modelled).
    pub fn new_game(stick: usize) -> StickType {
        let mut t = StickType::read_control_file(stick);
        t.value_for_constant = 0.65;
        t.absolute_dead_zone = 0.3;
        t.slew_k = 0.75;
        t
    }

    /// `CStickType::ReadControlFile(stick)`: 0 the left stick, 1 the right.
    pub fn read_control_file(stick: usize) -> StickType {
        if stick == 0 {
            StickType {
                min_stick_velocity: 0.01640625,
                velocity_dead_zone: 0.0099999998,
                absolute_dead_zone: 0.33000001,
                value_for_constant: 1.0,
                value_for_n: 1.0,
                velocity_separate: true,
                min_zero_velocity_time: 0.2,
                normalize: true,
                dilate: true,
                slew_on: false,
                slew_k: 1.0,
                curve: [false, false],
            }
        } else {
            StickType {
                min_stick_velocity: 0.01640625,
                velocity_dead_zone: 0.0099999998,
                absolute_dead_zone: 0.33000001,
                value_for_constant: 1.0,
                value_for_n: 3.0,
                velocity_separate: false,
                min_zero_velocity_time: 0.40000001,
                normalize: true,
                dilate: true,
                slew_k: 1.0,
                slew_on: true,
                curve: [true, true],
            }
        }
    }
}

/// The pad's stick state across frames.
#[derive(Clone, Debug)]
pub struct Pad {
    pub types: [StickType; 2],
    /// `m_lastStickVal`: each axis as the velocity test last saw it.
    pub last_val: [f32; 4],
    /// `m_deadTime`: how long each axis has rested.
    pub dead_time: [f32; 4],
    /// `m_slew`: each axis's value held for the slew limit.
    pub slew: [f32; 4],
    /// `m_stick` (`m_210`, the "dilated" view the pitch reads) and `m_220` after a tick: equal.
    pub stick: [f32; 4],
}

/// `StickValue`: `0.007843138f * (127.5f - raw)`.
pub fn stick_value(raw: u8) -> f32 {
    0.007843138f32 * (127.5f32 - raw as f32)
}

fn inside(v: f32, range: f32) -> bool {
    v < range && -v < range
}

fn saturate(v: &mut f32, lo: f32, hi: f32) {
    if *v < lo {
        *v = lo;
    } else if *v > hi {
        *v = hi;
    }
}

impl Pad {
    /// The pad as the mission finds it: the front end left the sticks centred far longer than any
    /// rest time (the record's first frame is checked for raw 128s by the caller), so each axis's
    /// last value is a centred byte's, its rest time past every threshold and its slew zero.
    pub fn centred() -> Pad {
        let c = stick_value(128);
        Pad {
            types: [StickType::read_control_file(0), StickType::read_control_file(1)],
            last_val: [c; 4],
            dead_time: [f32::MAX; 4],
            slew: [0.0; 4],
            stick: [0.0; 4],
        }
    }

    /// `CPad::CheckStickVelocity` (SOCOM 1's: the pair's test reads x twice).
    fn check_velocity(&mut self, x: &mut f32, y: &mut f32, stick: usize, dt: f32) {
        let t = self.types[stick];
        let i = stick * 2;
        let (mut zx, mut zy) = (false, false);
        if inside(*x, t.velocity_dead_zone) {
            if inside(*x - self.last_val[i], t.min_stick_velocity) {
                self.dead_time[i] += dt;
                if self.dead_time[i] > t.min_zero_velocity_time {
                    zx = true;
                }
            } else {
                self.dead_time[i] = 0.0;
            }
        }
        if inside(*y, t.velocity_dead_zone) {
            if inside(*y - self.last_val[i + 1], t.min_stick_velocity) {
                self.dead_time[i + 1] += dt;
                if self.dead_time[i + 1] > t.min_zero_velocity_time {
                    zy = true;
                }
            } else {
                self.dead_time[i + 1] = 0.0;
            }
        }
        self.last_val[i] = *x;
        self.last_val[i + 1] = *y;
        if !t.velocity_separate && !(zx && zx) {
            zx = false;
            zy = false;
        }
        if zx {
            *x = 0.0;
        }
        if zy {
            *y = 0.0;
        }
    }

    /// `CPad::Dilate` (dilation 1: the axes' ratio; `int ax = fabsf(x)` truncates, so with both
    /// axes inside 1 the ratio is never taken and k is sqrt(2)).
    fn dilate(&self, x: &mut f32, y: &mut f32, stick: usize) {
        if !self.types[stick].dilate {
            return;
        }
        let ax = x.abs() as i32;
        let ay = y.abs() as i32;
        let mut k = 1.0f32;
        if ay < ax {
            k = *y / *x;
        } else if ax < ay {
            k = *x / *y;
        }
        k = (1.0f32 + k.abs()).sqrt();
        *x *= k;
        *y *= k;
        saturate(x, -1.0, 1.0);
        saturate(y, -1.0, 1.0);
    }

    /// One `CPad::Tick(dt)` of the sticks from the libpad2 bytes LX LY RX RY (18, 19, 16, 17);
    /// answers `m_220`.
    pub fn tick(&mut self, raw: [u8; 4], dt: f32) -> [f32; 4] {
        let mut s = raw.map(stick_value);
        let [a, b, c, d] = &mut s;
        self.check_velocity(a, b, 0, dt);
        self.check_velocity(c, d, 1, dt);
        for (i, v) in s.iter_mut().enumerate() {
            if inside(*v, self.types[i / 2].absolute_dead_zone) {
                *v = 0.0;
            }
        }
        for st in 0..2 {
            let t = self.types[st];
            if !t.normalize {
                continue;
            }
            let dz = t.absolute_dead_zone;
            let (x, y) = (st * 2, st * 2 + 1);
            if s[x] > 0.0 {
                s[x] -= dz;
            }
            if s[y] > 0.0 {
                s[y] -= dz;
            }
            if s[x] < 0.0 {
                s[x] += dz;
            }
            if s[y] < 0.0 {
                s[y] += dz;
            }
            s[x] *= 1.0f32 / (1.0f32 - dz);
            s[y] *= 1.0f32 / (1.0f32 - dz);
            saturate(&mut s[x], -1.0, 1.0);
            saturate(&mut s[y], -1.0, 1.0);
        }
        let [a, b, c, d] = &mut s;
        self.dilate(a, b, 0);
        self.dilate(c, d, 1);
        // the power curve (RESPONSE), per axis
        for i in 0..4 {
            let t = self.types[i / 2];
            if !t.curve[i % 2] {
                continue;
            }
            let v = s[i];
            let sign = if v < 0.0 { -1.0f32 } else { 1.0 };
            let n = t.value_for_n as i32;
            let mut r = v * t.value_for_constant;
            for _ in 1..n {
                r *= v;
            }
            s[i] = sign * r.abs();
        }
        // SOCOM II's slew limit
        for i in 0..4 {
            let (st, axis) = (i / 2, i % 2);
            let t = self.types[st];
            if !(t.curve[axis] && t.slew_on) {
                continue;
            }
            let v = s[i];
            let k = t.slew_k;
            let mut a = dt + (1.0f32 - dt) * (1.0f32 - (0.87f32 + 0.13f32 * k));
            if dt > 1.0 {
                a = 1.0;
            }
            if k > 0.5 {
                a *= 1.0f32 / (0.5f32 + k);
            }
            let sign = if v < 0.0 { -1.0f32 } else { 1.0 };
            let q = &mut self.slew[st * 2 + axis];
            if sign * *q <= 0.0 {
                *q = 0.0;
            }
            if v.abs() > a + q.abs() {
                s[i] = sign * a + *q;
            }
            saturate(&mut s[i], -1.0, 1.0);
            *q = s[i];
        }
        self.stick = s;
        s
    }
}
