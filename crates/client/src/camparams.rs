//! Lane pworld6: CAMERA_PARAMS (zcam_main.cpp's `CCamera::CmdBeginParams` / `CmdTickParams`, the core id 0x45) on
//! the world's camera -- its tag_CAMERA_PARAMS as `pkt::camera::Camera` keeps them, which `CSaveLoad::Load` read
//! from the world (`Camera::load`) and every CAMERA_PARAMS since has changed.
//!
//! The command's record is `_camera_params_cmd` as CmdParseParams compiled it (0x28 bytes; MW's bit-fields from the
//! low bit): word 1 the flags (save, restore, fog set, fog, altitude fog set, altitude fog), word 2 the run time,
//! words 3-9 each track's offset (low half, from the record's start) and key count (high half) -- FOV, CLIP,
//! CLIP_ALL, FOG_COLOR, FOG_RANGE, FOG_ALTITUDE, LOD_MULTIPLIER -- the keys appended after (time and one, two or
//! three values). The tick applies the tracks in the game's order: FOV, CLIP_ALL, CLIP, FOG_COLOR, FOG_RANGE,
//! FOG_ALTITUDE, LOD_MULTIPLIER.

use pkt::camera::{Camera, p};

/// The camera's `m_saveParams` as SaveParams wrote it: the words it copies, `m_RangeScale` beside. `None` until a
/// save (the constructor's words are not known here: RestoreParams with no save before it is refused).
#[derive(Clone, Debug, Default)]
pub struct Saved(pub Option<([f32; 36], f32)>);

/// The world camera's parameters as the walk keeps them (`Mission::campar`): the camera, its save, CAMERA_PARAMS'
/// command id, the begins and ticks run.
#[derive(Clone, Debug)]
pub struct CamPar {
    pub cam: Camera,
    pub saved: Saved,
    pub id: u16,
    pub begins: usize,
    pub ticks: usize,
    /// The far plane at a particle source's making against the record's `[ms] W` (equal, differing).
    pub far_at_make: (usize, usize),
}

impl CamPar {
    /// The world's camera as `CSaveLoad::Load` leaves it (`params`: the world's tag_CAMERA_PARAMS, its 0x90 bytes).
    pub fn new(params: &[u8; 0x90]) -> CamPar {
        let mut cam = Camera::new();
        cam.load(params);
        CamPar {
            cam,
            saved: Saved::default(),
            id: 0x45,
            begins: 0,
            ticks: 0,
            far_at_make: (0, 0),
        }
    }
    /// tag_CAMERA_PARAMS' 0x90 bytes as they stand.
    pub fn params(&self) -> [u8; 0x90] {
        let mut b = [0u8; 0x90];
        for (i, x) in self.cam.p.iter().enumerate() {
            b[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
        }
        b
    }
}

/// The words SaveParams copies (and RestoreParams puts back through the setters).
const SAVED: [usize; 14] = [
    p::HFOV,
    p::VFOV,
    p::NEAR,
    p::MID,
    p::FAR,
    p::FOG_COLOR,
    p::FOG_COLOR + 1,
    p::FOG_COLOR + 2,
    p::FOG_COLOR + 3,
    p::FOG_NEAR,
    p::FOG_FAR,
    p::FOG_MID,
    p::FOG_BOTTOM,
    p::FOG_TOP,
];

fn w(rec: &[u8], at: usize) -> Result<u32, String> {
    rec.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| format!("CAMERA_PARAMS: the record ends before {at:#x}"))
}
fn f(rec: &[u8], at: usize) -> Result<f32, String> {
    w(rec, at).map(f32::from_bits)
}

/// `CmdBeginParams`: the parameters saved if asked, the fog switches set.
pub fn begin(cam: &mut Camera, saved: &mut Saved, rec: &[u8]) -> Result<(), String> {
    let fl = w(rec, 4)?;
    if fl & 1 != 0 {
        let mut s = saved.0.map_or([0.0; 36], |x| x.0);
        for i in SAVED {
            s[i] = cam.p[i];
        }
        // the switches: fog (bit 29) and altitude fog (bit 31) of the flags word
        let keep = s[p::FLAGS].to_bits() & !0xA000_0000;
        s[p::FLAGS] = f32::from_bits(keep | cam.p[p::FLAGS].to_bits() & 0xA000_0000);
        saved.0 = Some((s, cam.range_scale));
    }
    if fl & 4 != 0 {
        cam.set_fog_enabled(fl & 8 != 0);
    }
    if fl & 0x10 != 0 {
        cam.set_alt_fog(fl & 0x20 != 0);
    }
    Ok(())
}

/// A track's value at `t`: before its first key none; between two keys interpolated (`a + f * (b - a)`, f the
/// fraction); past the last, the last key's. `n` the values per key.
fn track<const N: usize>(rec: &[u8], word: usize, t: f32) -> Result<Option<[f32; N]>, String> {
    let ow = w(rec, word)?;
    let (off, count) = ((ow & 0xFFFF) as usize, (ow >> 16) as i32);
    if off == 0 {
        return Ok(None);
    }
    let stride = 4 * (N + 1);
    let key = |i: i32| -> Result<(f32, [f32; N]), String> {
        let at = off + stride * i as usize;
        let mut v = [0.0; N];
        for (k, x) in v.iter_mut().enumerate() {
            *x = f(rec, at + 4 + 4 * k)?;
        }
        Ok((f(rec, at)?, v))
    };
    if t < key(0)?.0 {
        return Ok(None);
    }
    for i in 0..count - 1 {
        let (t1, v1) = key(i + 1)?;
        if t <= t1 && !crate::particles::nc("cpnolerp") {
            let (t0, v0) = key(i)?;
            let fr = (t - t0) / (t1 - t0);
            return Ok(Some(std::array::from_fn(|k| v0[k] + fr * (v1[k] - v0[k]))));
        }
    }
    // past the last key (count 0 reads key -1: the game's, not met on the disc -- refused)
    if count < 1 {
        return Err("CAMERA_PARAMS: a track with no key".into());
    }
    Ok(Some(key(count - 1)?.1))
}

/// `CmdTickParams` at the command's timer `timer` (`ZAnim.m_CurSeq->cmd_timer`): whether done, `dt` left as the
/// game leaves it.
pub fn tick(cam: &mut Camera, saved: &Saved, rec: &[u8], timer: f32, dt: &mut f32) -> Result<bool, String> {
    let run_time = f(rec, 8)?;
    let mut t = *dt;
    let mut done = true;
    if run_time > 0.0 {
        if !(t + timer <= run_time) {
            t = run_time - timer;
            *dt -= t;
        } else {
            done = false;
            *dt = 0.0;
        }
        t += timer;
    }
    if crate::particles::nc("cpskip") {
        return Ok(done);
    }
    if let Some([h, v]) = track::<2>(rec, 0xC, t)? {
        cam.set_horizontal_fov(h);
        cam.set_vertical_fov(v);
    }
    if let Some([n, m, fa]) = track::<3>(rec, 0x14, t)? {
        cam.set_near_clip(n);
        cam.set_mid_clip(m);
        cam.set_far_clip(fa);
    }
    if let Some([n, m]) = track::<2>(rec, 0x10, t)? {
        cam.set_near_clip(n);
        cam.set_mid_clip(m);
    }
    if let Some([r, g, b]) = track::<3>(rec, 0x18, t)? {
        cam.p[p::FOG_COLOR..p::FOG_COLOR + 4].copy_from_slice(&[r, g, b, 0.0]);
    }
    if let Some([n, fa]) = track::<2>(rec, 0x1C, t)? {
        cam.p[p::FOG_NEAR] = n;
        cam.p[p::FOG_FAR] = fa;
    }
    if let Some([b, tp]) = track::<2>(rec, 0x20, t)? {
        cam.set_fog_bottom(b);
        cam.set_fog_top(tp);
    }
    if let Some([s]) = track::<1>(rec, 0x24, t)? {
        cam.range_scale = s;
    }
    if done && w(rec, 4)? & 2 != 0 && !crate::particles::nc("cpnorestore") {
        restore(cam, saved)?;
    }
    Ok(done)
}

/// `RestoreParams`: the saved parameters through their setters.
fn restore(cam: &mut Camera, saved: &Saved) -> Result<(), String> {
    let Some((s, rs)) = saved.0 else {
        return Err("CAMERA_PARAMS: RESTORE_PARAMS with no save before it (m_saveParams unknown)".into());
    };
    let fl = s[p::FLAGS].to_bits();
    cam.set_fog_enabled(fl & 0x2000_0000 != 0);
    cam.set_alt_fog(fl & 0x8000_0000 != 0);
    cam.set_half_horizontal_fov_radians(s[p::HFOV], true);
    cam.set_half_vertical_fov_radians(s[p::VFOV], true);
    cam.set_near_clip(s[p::NEAR]);
    cam.set_mid_clip(s[p::MID]);
    cam.set_far_clip(s[p::FAR]);
    cam.p[p::FOG_COLOR..p::FOG_COLOR + 4].copy_from_slice(&s[p::FOG_COLOR..p::FOG_COLOR + 4]);
    cam.p[p::FOG_NEAR] = s[p::FOG_NEAR];
    cam.p[p::FOG_FAR] = s[p::FOG_FAR];
    cam.p[p::FOG_MID] = s[p::FOG_MID];
    cam.set_fog_bottom(s[p::FOG_BOTTOM]);
    cam.set_fog_top(s[p::FOG_TOP]);
    cam.range_scale = rs;
    Ok(())
}
