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
        let mut r = Reticule { rettype: -1, floating, tex_size: [0.0; 2], pos: [0.0; 2], retsize: 0.0, bitmap_xy: [0; 2], bitmap_tex: None, refused: None };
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
            self.bitmap_tex = None;
            return;
        }
        if t == 4 {
            // the grenade's: no corner texture (m_floatingreticuleTex[4] is null); UpdateAccuracy's
            // `m_floatingreticule[m_rettype]` would read past the four corners -- its texture word is
            // the next member's -- so it is not run here; the corners go off (HudTick skips type 4)
            for f in &mut self.floating {
                f.on = false;
            }
            self.bitmap_tex = None;
            return;
        }
        if !(0..=1).contains(&t) {
            self.refused.get_or_insert("a reticle type but the sidearm's, the rifle's and the grenade's: not written");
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
        if self.rettype == 4 || self.rettype == -1 {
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
}
