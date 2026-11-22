//! `zdb::CCamera` as the render path uses it (zcamera/zcam_main.cpp, zcam_update.cpp,
//! fov.cpp): the constructor's defaults, `CSaveLoad::Load`'s parameters over them, the
//! field-of-view setters, `Update` -- the VU's frame block, the matrix set, the clip
//! planes, the fog terms -- and the tests the pipe asks of it (`TestFOV`, `TestFOG`,
//! `TestLandmarkFOG`, `GetZ`, `GetScaledRangeSquared`, `CanSeeRegion`).
//!
//! `sinf`/`cosf` are the host's libm, as the port's are (glibc's): held to the oracle's
//! camera (op 15 reports the trigonometry it got).

use crate::vu0::{self, Clip, M44};

/// `zVid` after `zVid_Init`, as the port's start-up leaves it (op 15 reports it).
pub const RENDER_WIDTH: u32 = 640;
pub const RENDER_HEIGHT: u32 = 448;
pub const ASPECT: [f32; 2] = [1.0, 1.0];
pub const MIN_Z: f32 = 10.0;
pub const MAX_Z: f32 = 65535.0;

/// `CCamera::m_do_region_test` as the image holds it (op 15 reports it).
pub const REGION_TEST: bool = true;

/// tag_CAMERA_PARAMS by word (0x90 bytes).
pub mod p {
    pub const QUAT: usize = 0;
    pub const FOG_COLOR: usize = 4;
    pub const HFOV: usize = 8;
    pub const VFOV: usize = 9;
    pub const NEAR: usize = 10;
    pub const MID: usize = 11;
    pub const FAR: usize = 12;
    pub const PX_FOG: usize = 13;
    pub const NX_FOG: usize = 16;
    pub const PZ_FOG: usize = 19;
    pub const NZ_FOG: usize = 22;
    pub const FOG_NEAR: usize = 25;
    pub const FOG_FAR: usize = 26;
    pub const FOG_MID: usize = 27;
    pub const FOG_A: usize = 28;
    pub const FOG_B: usize = 29;
    pub const FOG_DENSITY: usize = 30;
    pub const FOG_TOP: usize = 31;
    pub const FOG_BOTTOM: usize = 32;
    pub const LM_FOG_TOP: usize = 33;
    pub const LM_FOG_BOTTOM: usize = 34;
    /// The flags word: bit 29 fog, 30 directional fog, 31 altitude fog.
    pub const FLAGS: usize = 35;
}

const FOG_ENABLED: u32 = 1 << 29;
const DIRECTIONAL_FOG: u32 = 1 << 30;
const ALT_FOG: u32 = 1 << 31;

/// `tag_FrameSetup`: the 25 quadwords the camera hands the VU (scratchpad 0x70003E60).
pub const FRAME_QWC: usize = 25;

#[derive(Clone, Debug)]
pub struct Camera {
    /// tag_CAMERA_PARAMS, word by word (the flags word as its bits).
    pub p: [f32; 36],
    /// The node's `m_matrix`.
    pub matrix: M44,
    pub sin: [f32; 2],
    pub cos: [f32; 2],
    pub tan: [f32; 2],
    pub cot: [f32; 2],
    pub scrz: f32,
    pub landmark_far: f32,
    pub zoom_scale: f32,
    pub range_scale: f32,
    pub guard_min: [f32; 4],
    pub guard_max: [f32; 4],
    /// m_mtxSet: world-to-view, world-to-clip (the FOV test's), view-to-clip, view-to-screen.
    pub w2v: M44,
    pub w2clip_fov: M44,
    pub v2clip: M44,
    pub v2screen: M44,
    /// m_ClipSet: the view and near points, the near, left, right, top, bottom normals.
    pub clipset: [[f32; 4]; 7],
    pub screen_aspect: [f32; 2],
    pub screen_center: [f32; 2],
    pub screen_offset: [f32; 2],
    pub zmin: f32,
    pub zmax: f32,
    pub clip_volume: [f32; 4],
    pub fog_alt: [[f32; 4]; 2],
    pub lm_fog_alt: [[f32; 4]; 2],
    pub vu_fog_alt: [[f32; 4]; 2],
    pub vu_lm_fog_alt: [[f32; 4]; 2],
    pub fov_mask: u32,
    pub see_regions: u32,
    /// The VU block (tag_FrameSetup) as words.
    pub frame: [u32; 4 * FRAME_QWC],
    /// `data_004B4EB8`: the screen's horizontal shift Update leaves (VuDetailMap's TBP offset).
    pub detail_ofs: u32,
}

fn flag(p: &[f32; 36], f: u32) -> bool {
    p[p::FLAGS].to_bits() & f != 0
}

fn set_flag(p: &mut [f32; 36], f: u32, on: bool) {
    let w = p[p::FLAGS].to_bits();
    p[p::FLAGS] = f32::from_bits(if on { w | f } else { w & !f });
}

impl Camera {
    /// `GetFogColor()` after `Update`: `m_fog_color`, which `UpdateDirectionalFog`
    /// (zcam_update.cpp) recomputes when the directional fog is on -- the +x/-x and +z/-z
    /// colours the view's row 2 faces, weighted by its |x| and |z| over their sum. (`update`
    /// leaves the colour alone: no packet reads it; RenderWorld's FOGCOL and clear do.)
    pub fn fog_color(&self) -> [f32; 4] {
        let mut c = [
            self.p[p::FOG_COLOR],
            self.p[p::FOG_COLOR + 1],
            self.p[p::FOG_COLOR + 2],
            self.p[p::FOG_COLOR + 3],
        ];
        if !flag(&self.p, DIRECTIONAL_FOG) {
            return c;
        }
        let mut wz = self.matrix[10];
        let mut wx = self.matrix[8];
        let (cz, mut delta) = if wz >= 0.0 {
            (p::PZ_FOG, wz)
        } else {
            wz = -wz;
            (p::NZ_FOG, wz)
        };
        let cx = if wx >= 0.0 {
            delta += wx;
            p::PX_FOG
        } else {
            delta -= wx;
            wx = -wx;
            p::NX_FOG
        };
        if delta != 0.0 {
            delta = 1.0 / delta;
        }
        wx *= delta;
        wz *= delta;
        for k in 0..3 {
            c[k] = wx * self.p[cx + k] + wz * self.p[cz + k];
        }
        c
    }

    /// `CCamera::CCamera()` (its scrZ from the not yet written clip volume is left 0: Load
    /// sets it again; a world with no `cameras` key is refused by the caller).
    pub fn new() -> Camera {
        let mut c = Camera {
            p: [0.0; 36],
            matrix: vu0::IDENTITY,
            sin: [0.0; 2],
            cos: [0.0; 2],
            tan: [0.0; 2],
            cot: [0.0; 2],
            scrz: 0.0,
            landmark_far: 0.0,
            zoom_scale: 1.0,
            range_scale: 1.0,
            guard_min: [0.0; 4],
            guard_max: [0.0; 4],
            w2v: [0.0; 16],
            w2clip_fov: [0.0; 16],
            v2clip: [0.0; 16],
            v2screen: [0.0; 16],
            clipset: [[0.0; 4]; 7],
            screen_aspect: ASPECT,
            screen_center: [2048.0, 2048.0],
            screen_offset: [0.0, 0.0],
            zmin: MIN_Z,
            zmax: MAX_Z,
            clip_volume: [0.0; 4],
            fog_alt: [[0.0; 4]; 2],
            lm_fog_alt: [[0.0; 4]; 2],
            vu_fog_alt: [[0.0; 4]; 2],
            vu_lm_fog_alt: [[0.0; 4]; 2],
            fov_mask: 0x3F3F,
            see_regions: 1,
            frame: [0; 4 * FRAME_QWC],
            detail_ofs: 0,
        };
        c.set_horizontal_fov(70.0);
        c.set_vertical_fov(49.0);
        c.guard_min[3] = 4.0;
        c.p[p::NEAR] = 4.0;
        c.guard_max[3] = 300.0;
        c.p[p::FAR] = 300.0;
        c.p[p::MID] = 300.0;
        c.landmark_far = 300.0;
        set_flag(&mut c.p, FOG_ENABLED, true);
        c.p[p::FOG_NEAR] = 0.4 * c.p[p::FAR];
        c.p[p::FOG_FAR] = 0.9 * c.p[p::FAR];
        c.p[p::FOG_MID] = c.p[p::FOG_FAR];
        c.p[p::FOG_DENSITY] = 1.0;
        c.p[p::FOG_COLOR..p::FOG_COLOR + 4].copy_from_slice(&[0.4, 0.0, 0.0, 1.0]);
        set_flag(&mut c.p, DIRECTIONAL_FOG, false);
        c.p[p::PX_FOG..p::PX_FOG + 3].copy_from_slice(&[1.0, 0.0, 0.0]);
        c.p[p::NX_FOG..p::NX_FOG + 3].copy_from_slice(&[0.0, 1.0, 0.0]);
        c.p[p::PZ_FOG..p::PZ_FOG + 3].copy_from_slice(&[1.0, 0.0, 1.0]);
        c.p[p::NZ_FOG..p::NZ_FOG + 3].copy_from_slice(&[1.0, 1.0, 0.0]);
        set_flag(&mut c.p, ALT_FOG, true);
        c.p[p::FOG_TOP] = 20.0;
        c.p[p::FOG_BOTTOM] = 0.0;
        c.p[p::LM_FOG_TOP] = 120.0;
        c.p[p::LM_FOG_BOTTOM] = 100.0;
        c.fog_alt = [
            [0.0, c.p[p::FOG_BOTTOM], 0.0, 1.0],
            [0.0, 1.0 / (c.p[p::FOG_TOP] - c.p[p::FOG_BOTTOM]), 0.0, 0.0],
        ];
        c.lm_fog_alt = [
            [0.0, c.p[p::LM_FOG_BOTTOM], 0.0, 1.0],
            [0.0, 1.0 / (c.p[p::LM_FOG_TOP] - c.p[p::LM_FOG_BOTTOM]), 0.0, 0.0],
        ];
        c.update_fog_alt();
        c.update_fog_alt_vu();
        let w = c.p[p::FLAGS].to_bits() & 0xE000_0000;
        c.p[p::FLAGS] = f32::from_bits(w);
        c.guard_min = [0.0, 0.0, 0.0, c.p[p::NEAR]];
        c.guard_max = [4096.0, 4096.0, 0.0, c.p[p::FAR]];
        c.clip_volume = [(RENDER_WIDTH / 2) as f32, RENDER_HEIGHT as f32, c.zmin, c.zmax];
        c
    }

    /// `CSaveLoad::Load`'s camera: the parameters read whole, the guard band's w from the
    /// planes, the horizontal half angle 0.61086524 (35 degrees) with its tangent.
    pub fn load(&mut self, params: &[u8; 0x90]) {
        for (i, w) in params.as_chunks::<4>().0.iter().enumerate() {
            self.p[i] = f32::from_le_bytes(*w);
        }
        self.guard_min[3] = self.p[p::NEAR];
        self.guard_max[3] = self.p[p::FAR];
        self.set_half_horizontal_fov_radians(0.610_865_24, true);
    }

    pub fn set_half_horizontal_fov_radians(&mut self, f: f32, tan: bool) {
        self.p[p::HFOV] = f;
        self.sin[0] = f.sin();
        self.cos[0] = f.cos();
        if tan {
            self.tan[0] = self.sin[0] / self.cos[0];
            self.cot[0] = 1.0 / self.tan[0];
        } else {
            self.cot[0] = 1.0 / (self.sin[0] / self.cos[0]);
        }
        self.scrz = self.clip_volume[0] * self.cot[0];
    }

    pub fn set_horizontal_fov(&mut self, fov: f32) {
        self.p[p::HFOV] = 0.017_453_292 * (0.5 * fov);
        self.set_half_horizontal_fov_radians(self.p[p::HFOV], true);
    }

    pub fn set_half_vertical_fov_radians(&mut self, _f: f32, tan: bool) {
        let f = self.p[p::HFOV] * RENDER_HEIGHT as f32 / RENDER_WIDTH as f32;
        self.p[p::VFOV] = f;
        self.sin[1] = f.sin();
        self.cos[1] = f.cos();
        if tan {
            self.tan[1] = self.sin[1] / self.cos[1];
            self.cot[1] = 1.0 / self.tan[1];
        } else {
            self.cot[1] = 1.0 / (self.sin[1] / self.cos[1]);
        }
    }

    pub fn set_vertical_fov(&mut self, fov: f32) {
        self.p[p::VFOV] = 0.017_453_292 * (0.5 * fov);
        self.set_half_vertical_fov_radians(self.p[p::VFOV], true);
    }

    /// `SetNearClip` (inline: the guard band's w first, then the plane).
    pub fn set_near_clip(&mut self, f: f32) {
        self.guard_min[3] = f;
        self.p[p::NEAR] = f;
    }
    /// `SetFarClip` (inline: the guard band's w first, then the plane).
    pub fn set_far_clip(&mut self, f: f32) {
        self.guard_max[3] = f;
        self.p[p::FAR] = f;
    }
    /// `SetMidClip` (zcam_main.cpp): the mid plane, the far plane pushed out to it.
    pub fn set_mid_clip(&mut self, f: f32) {
        self.p[p::MID] = f;
        if f > self.p[p::FAR] {
            self.set_far_clip(f);
        }
    }
    /// `SetFogEnabled` (the flags word's bit 29).
    pub fn set_fog_enabled(&mut self, on: bool) {
        set_flag(&mut self.p, FOG_ENABLED, on);
    }
    /// `SetFogBottom`: the bound, then `UpdateFogAlt`.
    pub fn set_fog_bottom(&mut self, f: f32) {
        self.p[p::FOG_BOTTOM] = f;
        self.update_fog_alt();
    }
    /// `SetFogTop`: the bound, then `UpdateFogAlt`.
    pub fn set_fog_top(&mut self, f: f32) {
        self.p[p::FOG_TOP] = f;
        self.update_fog_alt();
    }

    fn update_fog_alt(&mut self) {
        self.fog_alt[1][1] = 1.0 / (self.p[p::FOG_TOP] - self.p[p::FOG_BOTTOM]);
        self.fog_alt[0][1] = self.p[p::FOG_BOTTOM];
        self.lm_fog_alt[1][1] = 1.0 / (self.p[p::LM_FOG_TOP] - self.p[p::LM_FOG_BOTTOM]);
        self.lm_fog_alt[0][1] = self.p[p::LM_FOG_BOTTOM];
    }

    /// `UpdateFogAltVU`: both pairs from `m_fog_alt` (the landmarks' too, as written).
    fn update_fog_alt_vu(&mut self) {
        self.vu_fog_alt = self.fog_alt;
        self.vu_lm_fog_alt = self.fog_alt;
        if !flag(&self.p, ALT_FOG) {
            self.vu_fog_alt[0][1] = -10000.0;
            self.vu_fog_alt[1][1] = 0.001;
            self.vu_lm_fog_alt[0][1] = -10000.0;
            self.vu_lm_fog_alt[1][1] = 0.001;
        }
        let (a, b) = (self.p[p::FOG_A], self.p[p::FOG_B]);
        self.vu_fog_alt[0][3] = a;
        self.vu_fog_alt[1][3] = b;
        self.vu_lm_fog_alt[0][3] = a;
        self.vu_lm_fog_alt[1][3] = b;
    }

    pub fn fog_enabled(&self) -> bool {
        flag(&self.p, FOG_ENABLED)
    }
    pub fn alt_fog(&self) -> bool {
        flag(&self.p, ALT_FOG)
    }
    /// `m_fog_alt_enabled` switched (RenderDelayedNodes' per-node switch).
    pub fn set_alt_fog(&mut self, on: bool) {
        set_flag(&mut self.p, ALT_FOG, on);
    }

    fn put(&mut self, at: usize, m: &[f32]) {
        for (i, f) in m.iter().enumerate() {
            self.frame[at / 4 + i] = f.to_bits();
        }
    }

    /// `CCamera::Update(ZCAM_NORMAL)` (the frustum's hull and the world position, which no
    /// packet reads, left out; the directional fog's colour likewise).
    pub fn update(&mut self) {
        let near = self.p[p::NEAR];
        let near_clip = 0.05 * near;
        self.frame[0..8].copy_from_slice(&[0x1000_0018, 0, 0, 0, 0, 0x1100_0000, 0x0100_0101, 0x6C17_0004]);
        self.frame[96..100].copy_from_slice(&[0x0000_8000, 0x3035_C000, 0x412, 0]);
        let max_z = self.landmark_far;
        self.v2screen = vu0::view_screen(
            self.scrz,
            self.screen_aspect[0],
            self.screen_aspect[1],
            self.screen_center[0] + self.screen_offset[0],
            self.screen_center[1] + self.screen_offset[1],
            self.zmin,
            self.zmax,
            near,
            max_z,
        );
        let one_over = 1.0 / (max_z - near);
        let mut v2c = vu0::unit();
        v2c[0] = self.screen_aspect[0] * self.scrz / self.clip_volume[0];
        v2c[5] = self.screen_aspect[1] * self.scrz / self.clip_volume[0];
        v2c[10] = one_over * (max_z + near);
        v2c[11] = 1.0;
        v2c[14] = one_over * (-2.0 * max_z * near);
        v2c[15] = 0.0;
        self.v2clip = v2c;

        let mid = self.p[p::MID];
        let one_over = 1.0 / (mid - near_clip);
        let mut fov = vu0::unit();
        fov[0] = ((self.screen_aspect[0] * self.scrz) as f64 / (self.clip_volume[0] as f64 + (self.screen_offset[0] as f64).abs())) as f32;
        fov[5] = ((self.screen_aspect[1] * self.scrz) as f64 / (self.clip_volume[1] as f64 + (self.screen_offset[1] as f64).abs())) as f32;
        fov[10] = one_over * (mid + near_clip);
        fov[11] = 1.0;
        fov[14] = one_over * (-2.0 * mid * near_clip);
        fov[15] = 0.0;

        let mut c2s = vu0::unit();
        c2s[0] = self.screen_aspect[0] * self.clip_volume[0];
        c2s[5] = self.screen_aspect[1] * self.clip_volume[1];
        c2s[10] = -0.5 * (self.zmax - self.zmin);
        c2s[12] = self.screen_center[0] + self.screen_offset[0];
        c2s[13] = self.screen_center[1] + self.screen_offset[1];
        c2s[14] = 0.5 * (self.zmax + self.zmin);
        c2s[15] = 1.0;
        self.put(0xA0, &c2s);

        let m = self.matrix;
        let mut w2v = [0f32; 16];
        w2v[0..4].copy_from_slice(&m[0..4]);
        for k in 0..4 {
            w2v[4 + k] = -m[4 + k];
            w2v[8 + k] = -m[8 + k];
        }
        w2v[12] = m[12];
        w2v[13] = m[13];
        w2v[14] = m[14];
        w2v[15] = 1.0;
        self.w2v = vu0::invers(&w2v);
        let w2clip = vu0::mul(&self.v2clip, &self.w2v);
        let w2screen = vu0::mul(&self.v2screen, &self.w2v);
        self.w2clip_fov = vu0::mul(&fov, &self.w2v);
        self.put(0x60, &w2clip);
        self.put(0x20, &w2screen);

        let mut left = [1.0f32, 0.0, 0.0, 0.0];
        let mut top = [0.0f32, -1.0, 0.0, 0.0];
        let nearn = [0.0f32, 0.0, -1.0, 0.0];
        let t = 0.5 * RENDER_WIDTH as f32;
        let t = ((t as f64 + (self.screen_offset[0] as f64).abs()) / (self.screen_aspect[0] * self.scrz) as f64) as f32;
        rotate_y(&mut left, t);
        let right = [-left[0], left[1], left[2], left[3]];
        let t = 0.5 * RENDER_HEIGHT as f32;
        let t = ((t as f64 + (self.screen_offset[1] as f64).abs()) / (self.screen_aspect[1] * self.scrz) as f64) as f32;
        rotate_x(&mut top, t);
        let bottom = [top[0], -top[1], top[2], top[3]];
        let left = vu0::apply(&m, &left);
        let right = vu0::apply(&m, &right);
        let top = vu0::apply(&m, &top);
        let bottom = vu0::apply(&m, &bottom);
        let nearn = vu0::apply(&m, &nearn);
        let view = [m[12], m[13], m[14], 1.0];
        let s1: [f32; 4] = std::array::from_fn(|i| nearn[i] * near_clip);
        let s2: [f32; 4] = std::array::from_fn(|i| s1[i] * 1.0001);
        let nearp: [f32; 4] = std::array::from_fn(|i| view[i] + s2[i]);
        self.clipset = [view, nearp, nearn, left, right, top, bottom];

        self.p[p::FOG_B] = -255.0 / (self.p[p::FOG_FAR] - self.p[p::FOG_NEAR]);
        self.p[p::FOG_A] = 255.0 - self.p[p::FOG_NEAR] * self.p[p::FOG_B];
        let (a, b) = (self.p[p::FOG_A], self.p[p::FOG_B]);
        self.put(0x160, &[0.0, 0.0, 0.0, a, 0.0, 0.0, 0.0, b]);
        if self.alt_fog() {
            self.update_fog_alt();
        }
        self.update_fog_alt_vu();
        self.detail_ofs = if 1.0 == self.screen_aspect[0] {
            0
        } else {
            (-3.0 * self.screen_aspect[0]) as i32 as u32
        };
    }

    /// `CWorld::Update`'s global lights into the block (the flags it tests are up after a
    /// load: the first frame writes them, later ones find the same words there).
    pub fn global_lights(&mut self, g: &[f32; 28]) {
        let d = |i: usize| -> [f32; 4] { g[4 * i..4 * i + 4].try_into().unwrap() };
        let mut n = vu0::normal_light(&d(0), &d(1), &d(2));
        n[15] = 1.0;
        self.put(0xE0, &n);
        self.put(0x120, &g[12..28]);
    }

    /// `GetZ`: (the camera's position - the point) . its direction, the w lane's ACC chain.
    pub fn get_z(&self, pos: &[f32; 3]) -> f32 {
        let dir = &self.matrix[8..12];
        let cp = &self.matrix[12..16];
        let mut d = [0f32; 3];
        for k in 0..3 {
            d[k] = cp[k] - pos[k];
        }
        for k in 0..3 {
            d[k] *= dir[k];
        }
        let mut acc = 1.0 * d[0];
        acc += 1.0 * d[1];
        acc + 1.0 * d[2]
    }

    /// `GetScaledRangeSquared`.
    pub fn scaled_range_sq(&self, pos: &[f32; 3]) -> f32 {
        let d = [self.matrix[12] - pos[0], self.matrix[13] - pos[1], self.matrix[14] - pos[2]];
        self.zoom_scale * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    }

    /// `CanSeeRegion(region)`: region 0 the outdoors (1); with the region test on (the
    /// image's [`REGION_TEST`]) only the regions `m_SeeRegions` lists -- the constructor's 1,
    /// until the app camera's regions are set (nothing in op 15 sets them).
    /// `SetCameraCanSeeRegions(regions)` (the player's none: op 15 sets only the camera's).
    pub fn set_camera_regions(&mut self, regions: u32) {
        if regions != 0 {
            self.see_regions = 1 | regions;
        }
    }

    pub fn can_see_region(&self, region: u32) -> bool {
        let region = if region == 0 { 1 } else { region };
        !REGION_TEST || self.see_regions & region != 0
    }

    /// `TestFOV(bbox8, &clipWord, true)`: the verdict and the clip word.
    pub fn test_fov(&self, clip: &mut Clip, corners: &[[f32; 4]; 8]) -> (i32, u32) {
        let cw = vu0::clip_bbox(clip, &self.w2clip_fov, corners);
        if cw & (self.fov_mask & 0x3F) != 0 {
            return (2, cw);
        }
        if cw & (self.fov_mask & 0x3F00) == 0 {
            return (1, cw);
        }
        let w2screen: M44 = std::array::from_fn(|i| f32::from_bits(self.frame[8 + i]));
        if vu0::outside_guard_band(&self.guard_min, &self.guard_max, &w2screen, corners) != 0 {
            return (0, cw);
        }
        (1, cw)
    }

    /// `TestFOG(pos, radius)` (`fogCheck` true).
    pub fn test_fog(&self, pos: &[f32; 3], radius: f32) -> bool {
        let mut fog = self.fog_enabled();
        let mut alt = false;
        if fog {
            alt = if self.alt_fog() {
                pos[1] - radius < self.p[p::FOG_TOP]
            } else {
                false
            };
            if radius + self.get_z(pos) < self.p[p::FOG_NEAR] {
                fog = false;
            }
        }
        alt | fog
    }

    /// `TestLandmarkFOG(pos, radius)`.
    pub fn test_landmark_fog(&self, pos: &[f32; 3], radius: f32) -> bool {
        let mut fog = self.fog_enabled();
        let mut alt = false;
        if fog {
            alt = if self.alt_fog() {
                pos[1] - radius < self.p[p::LM_FOG_TOP]
            } else {
                false
            };
            let d = [pos[0] - self.matrix[12], pos[1] - self.matrix[13], pos[2] - self.matrix[14]];
            if radius + (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < self.p[p::FOG_NEAR] {
                fog = false;
            }
        }
        alt | fog
    }

    /// The VU block's world-to-screen matrix.
    pub fn w2screen(&self) -> M44 {
        std::array::from_fn(|i| f32::from_bits(self.frame[8 + i]))
    }
}

impl Default for Camera {
    fn default() -> Self {
        Camera::new()
    }
}

/// `CPnt4D::Rotate_AxisY`.
fn rotate_y(v: &mut [f32; 4], a: f32) {
    let (c, s) = (a.cos(), a.sin());
    let (zz, xx) = (v[2], v[0]);
    v[0] = xx * c + zz * s;
    v[2] = zz * c - xx * s;
}

/// `CPnt4D::Rotate_AxisX`.
fn rotate_x(v: &mut [f32; 4], a: f32) {
    let (c, s) = (a.cos(), a.sin());
    let ns = -s;
    let (zz, yy) = (v[2], v[1]);
    v[1] = yy * c + zz * ns;
    v[2] = yy * s + zz * c;
}
