//! The reticle's spread (lane hud2): Apps/FTS/hud_bitmapreticule.cpp's BitmapReticule -- the part of its
//! HudTick that follows the kit (ChangeReticule on the item's reticle, the centre from `m_retpos` +
//! `m_retoffset`, `m_bitmap` placed there) and UpdateAccuracy's four floating corners (`m_floatingreticule`,
//! C2DBitmapPolys at the spread `m_retsize` -- halved in third person -- from the centre, flipped per
//! corner). Its input is the kit's reticle state ([`KitRet`]: CZKit::TickReticule's and the shots'
//! dilation, a record's `[hd] K` line or the kit's own).
//!
//! Not modelled (said, not guessed): the corners' and the bitmap's colour (UpdateColor: the reticle DI's
//! target -- enemy, ally, mate -- and the blocked shot's colour), the miss mark (`m_miss_x`: the body's
//! blocked-shot state), the threat arrows (the AI's threat directions and scales), the health bar, the
//! timers, the grenade bar, the scope and NVG lenses (a zoomed kit is refused), the range text. Reticle
//! types other than the sidearm's and the rifle's (0, 1: the else arm of UpdateAccuracy) are refused.

use crate::hudmsg::BitmapPoly;
use ui::hud::Leaf;

/// The kit's reticle state the HUD reads (the record's `[hd] K` line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KitRet {
    pub pos: [f32; 2],
    pub offset: [f32; 2],
    pub retsize: f32,
}

/// `CZKit::GetReticuleByIndex` for an unzoomed body (not the binoculars' zoom class, no scope zoom): the
/// launcher's arm refused (its fire mode).
pub fn reticule_of(id: Option<u8>) -> Result<i32, &'static str> {
    let Some(id) = id else { return Ok(-1) };
    if ui::equip::is_launcher(id) {
        return Err("a launcher's reticle (its fire mode): not written");
    }
    Ok(match id {
        151 | 152 => -1,
        11 => 9,
        4..=30 => 0,
        31..=80 => 1,
        81..=90 => 2,
        91..=120 => 1,
        121..=140 => 4,
        153..=189 => 4,
        190..=253 => 0,
        _ => -1,
    })
}

/// `m_floatingreticuleTex` by type.
const FLOATING: [Option<&[u8]>; 10] = [
    Some(b"ret_sidearm_02.tif"),
    Some(b"ret_rifle_02.tif"),
    Some(b"ret_shotgun_02.tif"),
    Some(b"ret_rocket_02.tif"),
    None,
    None,
    None,
    Some(b"ret_binocs2.tif"),
    None,
    Some(b"ret_laser_designator.tif"),
];
/// `m_reticuleTex` by type.
const RETICULE: [&[u8]; 10] = [
    b"ret_sidearm_01.tif",
    b"ret_rifle_01.tif",
    b"ret_shotgun_01.tif",
    b"ret_rocket_01.tif",
    b"ret_grenade_02.tif",
    b"ret_scope_02.tif",
    b"ret_scope_01.tif",
    b"ret_binocs.tif",
    b"nvg_part.tif",
    b"ret_sidearm_01.tif",
];

/// The modelled part of BitmapReticule.
#[derive(Clone, Debug)]
pub struct Reticule {
    pub rettype: i32,
    pub floating: [BitmapPoly; 4],
    pub tex_size: [f32; 2],
    pub pos: [f32; 2],
    pub retsize: f32,
    /// `m_bitmap`'s corner and texture (its SetPos takes ints).
    pub bitmap_xy: [i32; 2],
    pub bitmap_tex: Option<Vec<u8>>,
    /// (lane hud4) `m_bitmap`'s on bit (ChangeReticule: on for types 0-3 and 9, off for -1 and the
    /// grenade's 4 -- which still loads its texture).
    pub bitmap_on: bool,
    /// (lane hud4) SetGBarVal's form of `m_bitmap` (the grenade's: CHUD::Tick calls it every frame for a
    /// fire class 3 item): Load(x - h/2, y - w/2, x, y + w/2) -- the texture's width and height swapped,
    /// as written -- SetUV(0, 0, 0.5, 1), off.
    pub bitmap_half: bool,
    pub refused: Option<&'static str>,
}

impl Reticule {
    /// Init's corners (SetTrans(100), SetUV(0.03, 0.03, 1, 1), off), then ChangeReticule(0); the centre
    /// (320, 224).
    pub fn init(size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) -> Reticule {
        let mut floating: [BitmapPoly; 4] = Default::default();
        for f in &mut floating {
            f.set_trans(100.0);
            f.set_uv(0.03, 0.03, 1.0, 1.0);
            f.on = false;
        }
        let mut r = Reticule {
            rettype: -1,
            floating,
            tex_size: [0.0; 2],
            pos: [0.0; 2],
            retsize: 0.0,
            bitmap_xy: [0; 2],
            bitmap_tex: None,
            bitmap_on: false,
            bitmap_half: false,
            refused: None,
        };
        r.change(0, size, false);
        r.pos = [320.0, 224.0];
        r
    }

    /// `ChangeReticule(type)` -- the part for types -1, 0, 1 (the corners loaded with the type's texture
    /// and their size taken, UpdateAccuracy, the corners and the bitmap on; -1 all off).
    pub fn change(&mut self, t: i32, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>, third: bool) {
        if t != -1 && size(RETICULE[t as usize]).is_none() {
            return;
        }
        self.rettype = t;
        if t == -1 {
            for f in &mut self.floating {
                f.on = false;
            }
            self.bitmap_on = false;
            return;
        }
        if t == 4 {
            // the grenade's: no corner texture (m_floatingreticuleTex[4] is null); UpdateAccuracy's
            // `m_floatingreticule[m_rettype]` would read past the four corners -- its texture word is
            // the next member's -- so it is not run here; the corners go off (HudTick skips type 4)
            for f in &mut self.floating {
                f.on = false;
            }
            // m_bitmap loaded with ret_grenade_02 and left off
            self.bitmap_tex = Some(RETICULE[4].to_vec());
            self.bitmap_on = false;
            self.bitmap_half = false;
            if let Some((w, h)) = size(RETICULE[4]) {
                self.bitmap_xy = [(self.pos[0] - 0.5 * w as f32) as i32, (self.pos[1] - 0.5 * h as f32) as i32];
            }
            return;
        }
        if !(0..=1).contains(&t) {
            self.refused
                .get_or_insert("a reticle type but the sidearm's, the rifle's and the grenade's: not written");
            return;
        }
        let ft = FLOATING[t as usize];
        if let Some(n) = ft.filter(|n| size(n).is_some()) {
            for f in &mut self.floating {
                f.load_zero(Some(n));
            }
        }
        let tex = ft.filter(|n| size(n).is_some()).unwrap_or(RETICULE[t as usize]);
        if let Some((w, h)) = size(tex) {
            self.tex_size = [w as f32, h as f32];
        }
        self.update_accuracy(third);
        for f in &mut self.floating {
            f.on = true;
        }
        // m_bitmap.Load at the centre less half the texture (HudTick's SetPos places it again)
        self.bitmap_tex = Some(RETICULE[t as usize].to_vec());
        self.bitmap_on = true;
        self.bitmap_half = false;
    }

    /// HudTick's kit part: the item's reticle changed, the centre and the bitmap placed, UpdateAccuracy.
    /// `third` is `m_zoomstate == ZOOMSTATE_3RDPERSON`.
    pub fn hud_tick(&mut self, k: &KitRet, t: Result<i32, &'static str>, third: bool, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        match t {
            Ok(t) if t != self.rettype => self.change(t, size, third),
            Ok(_) => {}
            Err(e) => {
                self.refused.get_or_insert(e);
                return;
            }
        }
        if self.rettype == 4 {
            // CHUD::Tick's SetGBarVal (a fire class 3 item: every grenade's reticle is 4)
            self.bitmap_half = true;
            return;
        }
        if self.rettype == -1 {
            return;
        }
        self.retsize = k.retsize;
        let x = k.pos[0] + k.offset[0];
        let y = k.pos[1] + k.offset[1];
        if let Some((w, h)) = size(RETICULE[self.rettype as usize]) {
            let px = 320.0 + x;
            let py = 224.0 + y;
            self.pos = [px, py];
            if self.rettype != 9 {
                self.bitmap_xy = [(px - 0.5 * w as f32) as i32, (py - 0.5 * h as f32) as i32];
            }
        }
        self.update_accuracy(third);
    }

    /// UpdateAccuracy's corners (the else arm: types 0 and 1).
    fn update_accuracy(&mut self, third: bool) {
        if !(0..=1).contains(&self.rettype) || self.floating[self.rettype as usize].tris[0].texture.is_none() {
            return;
        }
        let size = if third { 0.5 * self.retsize } else { self.retsize };
        let [px, py] = self.pos;
        let [sx, sy] = self.tex_size;
        let r = px + size;
        let d = py + size;
        let l = px - size;
        let u = py - size;
        let one = 1.0f32;
        let xe = px + one;
        let ye = py - one;
        self.floating[0].set_pos8([r, ye, r, ye + sy, r + sx, ye + sy, r + sx, ye]);
        self.floating[0].flip_xy();
        self.floating[1].set_pos8([xe - sx, u - sy, xe - sx, u, xe, u, xe, u - sy]);
        self.floating[2].set_pos8([l - sx, ye, l - sx, ye + sy, l, ye + sy, l, ye]);
        self.floating[2].flip_xy();
        self.floating[2].flip_x();
        self.floating[3].set_pos8([xe - sx, d, xe - sx, d + sy, xe, d + sy, xe, d]);
        self.floating[3].flip_x();
    }

    /// The corners' leaves (UpdateColor's colour is not modelled: the caller compares without it).
    pub fn leaves(&self, out: &mut Vec<Leaf>) {
        for f in &self.floating {
            f.leaves(out);
        }
    }

    /// (lane hud4) `m_bitmap`'s leaf (C2DBitmap: Load at the texture's size, HudTick's SetPos at the
    /// centre less half of it): `None` while the type has no bitmap (-1, the grenade's). Its colour is
    /// UpdateColor's (not modelled: the constructor's grey). The grenade's place is Load's (the centre
    /// as it stood), not HudTick's (it skips type 4): kept from the last placed.
    pub fn bitmap_leaf(&self, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) -> Option<Leaf> {
        let t = self.bitmap_tex.as_ref()?;
        let mut b = crate::hud::Bmp::default();
        if self.bitmap_half {
            let (w, h) = size(t)?;
            let (hh, hw) = (0.5 * w as f32, 0.5 * h as f32);
            let (x, y) = (self.pos[0], self.pos[1]);
            b.texture = Some(t.clone());
            b.b.x = (x - hw) as i32;
            b.b.y = (y - hh) as i32;
            b.b.w = (x - (x - hw)) as i32;
            b.b.h = ((y + hh) - (y - hh)) as i32;
            b.set_uv(0.0, 0.0, 0.5, 1.0);
            b.on = false;
            return Some(b.leaf());
        }
        b.load(self.bitmap_xy[0] as f32, self.bitmap_xy[1] as f32, Some(t), size);
        b.set_uv(0.0, 0.0, 1.0, 1.0);
        b.on = self.bitmap_on;
        Some(b.leaf())
    }
}

/// (lane hud3) The kit's reticle state CZKit::TickReticule and CZKit::Recoil (seal_kit.cpp) keep -- what
/// [`KitRet`] is read from: `m_retoffsetx/y`, `m_retsize`, `m_prev_retsize`, `m_retsizegoal`, `m_retmin`,
/// `m_retmax` (`m_18`/`m_1c`, the sniper's drift, are not written here: [`Spread::ret`] takes them).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spread {
    pub offset: [f32; 2],
    pub retsize: f32,
    pub prev_retsize: f32,
    pub goal: f32,
    pub min: f32,
    pub max: f32,
}

/// What TickReticule reads off the mover (the worked turret `m_eb8`, else the SEAL): `m_velM`, `m_velR`,
/// `m_60` (CSealCtrl::TickAimPitch's pitch rate), and off the SEAL its airborne bit and `m_1350`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub vel_m: [f32; 3],
    pub vel_r: [f32; 3],
    pub m_60: f32,
    pub airborne: bool,
    pub m_1350: [f32; 3],
}

fn sq(v: [f32; 3]) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

impl Spread {
    /// The HUD's view of it (BitmapReticule::HudTick's reads), `pos` the kit's `m_18`/`m_1c`.
    pub fn ret(&self, pos: [f32; 2]) -> KitRet {
        KitRet {
            pos,
            offset: self.offset,
            retsize: self.retsize,
        }
    }

    /// `CZKit::TickReticule(dT)` for the player's kit, `mods` the item's `TargetMods(GetStance(true))` and
    /// `id_type` its GetIDType -- `None`: the selected item is no CZFTSWeapon (nothing changes).
    pub fn tick(&mut self, mods: Option<(&ui::equip::TargetMods, u8)>, m: &Motion, dt: f32) {
        let Some((mods, ty)) = mods else { return };
        if matches!(ty, 151 | 121 | 190 | 201) {
            self.min = 0.0;
            self.max = 0.0;
        } else {
            self.min = mods.min;
            self.max = mods.max;
        }
        if self.retsize < self.min {
            self.retsize = self.min;
        }
        let rate = mods.knock_return * dt;
        for o in &mut self.offset {
            if *o > 0.0 {
                *o -= rate;
                if *o < 0.0 {
                    *o = 0.0;
                }
            }
            if *o < 0.0 {
                *o += rate;
                if *o > 0.0 {
                    *o = 0.0;
                }
            }
        }
        let mut dilate = 1.0f32 / 65.0 * sq(m.vel_m) * mods.dilate_upon_movement_mult;
        dilate += 30.0 * (5.29 * sq(m.vel_r));
        dilate += 30.0 * (5.29 * (m.m_60 * m.m_60));
        if m.airborne {
            dilate += 1.0f32 / 65.0 * sq(m.m_1350);
        }
        let lim = self.min + (self.max - self.min);
        if dilate > lim {
            dilate = lim;
        }
        self.goal = if dilate < self.min {
            self.min
        } else if dilate > self.max {
            self.max
        } else {
            dilate
        };
        let rate = mods.constrict * dt;
        self.prev_retsize = self.retsize;
        if self.retsize < self.goal {
            self.retsize += mods.dilate_upon_movement;
            if self.retsize > self.goal {
                self.retsize = self.goal;
            }
        } else if self.retsize > self.goal {
            self.retsize -= rate;
            if self.retsize < self.goal {
                self.retsize = self.goal;
            }
        }
    }

    /// `CZKit::Recoil(w)` for the player's kit (a mounted body -- `m_200` 4 or more -- keeps only the
    /// rumble: `mounted`), `burst` `m_burst_count`. The knock's clamp is `knockmax` times the camera's scale
    /// (`m_screenAspect[1]` by the aim point's and the eye's depths, GetZ) and `m_screenAspect[0]`: `lim`
    /// gives those two scales; `None` leaves the offsets unclamped and answers false (refused: the caller
    /// must not trust the offsets past a knock). The spread's dilation needs no camera.
    pub fn recoil(
        &mut self,
        w: &ui::equip::Weapon,
        mods: &ui::equip::TargetMods,
        burst: i32,
        mounted: bool,
        lim: Option<(f32, f32)>,
    ) -> bool {
        let n = burst.wrapping_add(1).wrapping_sub(w.acc_burst_min);
        let mut b = 0.0f32;
        if n > 0 {
            let shots = if w.acc_burst_max < n { w.acc_burst_max as f32 } else { n as f32 };
            b = shots * w.acc_slope;
        }
        if mounted {
            return true;
        }
        let shot = mods.knock_count;
        if burst == shot {
            self.offset[1] -= mods.knock * mods.wiggle_report;
        } else if shot < burst {
            self.offset[1] -= mods.knock;
        }
        let ok = if let Some((scl, aspx)) = lim {
            let (ylim, xlim) = (mods.knock_max * scl, mods.knock_max * aspx);
            if self.offset[1] > ylim {
                self.offset[1] = ylim;
            } else if self.offset[1] < -ylim {
                self.offset[1] = -ylim;
            }
            if self.offset[0] > xlim {
                self.offset[0] = xlim;
            } else if self.offset[0] < -xlim {
                self.offset[0] = -xlim;
            }
            true
        } else {
            false
        };
        self.prev_retsize = self.retsize;
        self.retsize += mods.dilate_upon_fire + mods.dilate_upon_fire * b;
        if self.retsize < mods.min {
            self.retsize = mods.min;
        } else if self.retsize > mods.max {
            self.retsize = mods.max;
        }
        ok
    }
}

/// (lane hud6) CZKit::Recoil's clamp scales: `m_screenAspect[0]` (x) and `m_screenAspect[1]` scaled by the
/// depths (CCamera::GetZ: `(cam pos - p) . cam dir`, summed x, y, z) of the aim point `m_1458` and the fire
/// position `m_curr_firepos + m_posW` -- `scl * (z - z_fire) / z`, unscaled where they agree. `cam` the world
/// camera's matrix (row 2 its direction, row 3 its place), `zoom_aspect` its `m_screenAspect[0]`
/// (CAppCamera::SetZoom: zoom x zVid.aspect[0]); `[1]` is zoom x zVid.aspect[1], the same only where the
/// video mode's two aspects are 1 (NTSC) -- `None` otherwise (refused). A turret's point (`m_eb8`) is the
/// caller's to refuse.
pub fn knock_lim(
    cam: &[f32; 16],
    zoom_aspect: f32,
    vid_aspect: f32,
    point: [f32; 3],
    firepos: [f32; 3],
    pos: [f32; 3],
) -> Option<(f32, f32)> {
    if vid_aspect != 1.0 {
        return None;
    }
    let get_z = |p: [f32; 3]| {
        let d = [(cam[12] - p[0]) * cam[8], (cam[13] - p[1]) * cam[9], (cam[14] - p[2]) * cam[10]];
        let mut acc = 1.0f32 * d[0];
        acc += 1.0 * d[1];
        acc += 1.0 * d[2];
        acc
    };
    let b = [firepos[0] + pos[0], firepos[1] + pos[1], firepos[2] + pos[2]];
    let (aspx, scl) = (zoom_aspect, zoom_aspect);
    let z = get_z(point);
    let d = z - get_z(b);
    Some((if d == 0.0 { scl } else { scl * d / z }, aspx))
}
