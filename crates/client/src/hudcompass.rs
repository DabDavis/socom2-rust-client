//! The HUD's compass computed (lane hud5): hud_mapcompass.cpp's MapCompass -- the strip (`m_poly`, a
//! C2DBitmapPoly textured compass_lo.tif) turned to the owner's look, and one icon and one arrow per
//! slot of `theCompass` (CCompassAnchor: the entities', the objectives', the nav points'), each icon
//! placed on the strip by the anchor's bearing, its arrow out past the end when it is far, the far nav
//! points' icons off but the nearest's (by the AI map cells).
//!
//! **hd4's collapsed strip was the port's**: hud_mapcompass.cpp's view of the owner's node read its
//! forward row at MW's 0x20 where the host's CNode has the matrix at 0x10 -- the up row, (0, 1, 0),
//! zeroed to a null look, so Rotate_Zaxis(0, 0) put every corner on the centre; `m_tex_width` was 128
//! throughout (decomp 2026-11-22, lane hud5: the view at the host's place under Z_PORT).
//!
//! Inputs per tick ([`Input`]): dT, the owner's node forward and position, its AI map location word,
//! and the anchors (bits, type, `m_posW`, the AI map location of a nav point). Not modelled (said):
//! an anchor's own point colour (`GetPoint`: a restrained SEAL's) -- [`Anchor::point`] carries it when
//! known; the network game's talker anchor and kept types (single player only).

use crate::hud::Tri;
use ui::hud::Leaf;

/// `s_ptCompassCenter`.
pub const CENTER: [f32; 2] = [565.0, 90.0];
const PULSE_SPEED: f32 = 250.0;
const PULSE_MIN: f32 = 64.0;
const PULSE_MAX: f32 = 128.0;
const DIST_REJECT: f32 = 900.0;
const FADE_FLOOR: f32 = 0.4;
const STRIP_TEX: &[u8] = b"compass_lo.tif";

/// InitHUD_Compass's anchor images, by type (10 falls back to 1's when missing).
pub const ANCHOR_IMG: [&str; 38] = [
    "ret_triangle.tif",
    "ret_bomb.tif",
    "ret_base.tif",
    "ret_base.tif",
    "ret_hostage.tif",
    "ret_friendly.tif",
    "ret_extraction.tif",
    "ret_objective.tif",
    "ret_objective.tif",
    "hud_talk.tif",
    "small_compass.tif",
    "small_compass.tif",
    "ret_able.tif",
    "ret_bravo.tif",
    "ret_nav_01.tif",
    "ret_nav_02.tif",
    "ret_nav_03.tif",
    "ret_nav_04.tif",
    "ret_nav_05.tif",
    "ret_nav_06.tif",
    "ret_nav_07.tif",
    "ret_nav_08.tif",
    "ret_nav_09.tif",
    "ret_nav_10.tif",
    "ret_nav_11.tif",
    "ret_nav_12.tif",
    "ret_nav_13.tif",
    "ret_nav_14.tif",
    "ret_nav_15.tif",
    "ret_nav_16.tif",
    "ret_nav_17.tif",
    "ret_nav_18.tif",
    "ret_nav_19.tif",
    "ret_nav_20.tif",
    "ret_nav_21.tif",
    "ret_nav_22.tif",
    "ret_nav_23.tif",
    "ret_nav_24.tif",
];

/// InitHUD_Compass's colours, by type.
pub fn anchor_clr(t: usize) -> [f32; 3] {
    match t {
        0 => [86.0, 63.0, 27.0],
        1 => [62.0, 62.0, 32.0],
        2 => [40.0, 62.0, 36.0],
        3 => [62.0, 37.0, 36.0],
        4 => [62.0, 49.0, 36.0],
        5 => [32.0, 49.0, 128.0],
        6 => [36.0, 40.0, 62.0],
        7 => [76.0, 70.0, 32.0],
        8 => [70.0, 76.0, 76.0],
        9 | 12 | 13 => [32.0, 62.0, 62.0],
        10 => [64.0, 12.0, 12.0],
        11 => [100.0, 64.0, 32.0],
        _ => [32.0, 62.0, 32.0],
    }
}

/// One slot of `theCompass` (CCompassAnchor), as MapCompass::Tick reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub enabled: bool,
    pub ty: u32,
    pub pos: [f32; 3],
    /// `m_aiMapLoc`'s word (CAiMapLoc: map id 6 bits, x 13, y 13), a nav point's.
    pub maploc: Option<u32>,
    /// `GetPoint`'s colour, when the anchor has a current point (None: the type's colour).
    pub point: Option<[f32; 3]>,
}

/// One tick's reads.
#[derive(Clone, Debug)]
pub struct Input<'a> {
    pub dt: f32,
    pub fwd: [f32; 3],
    pub pos: [f32; 3],
    pub maploc: u32,
    pub anchors: &'a [Option<Anchor>],
}

fn loc_xy(w: u32) -> (i32, i32) {
    (((w >> 6) & 0x1fff) as i32, (w >> 19) as i32)
}

/// A C2DBitmapPoly: its two triangles and texture.
#[derive(Clone, Debug)]
pub struct BPoly {
    pub t: [Tri; 2],
    pub tex: Option<Vec<u8>>,
    pub on: bool,
}

/// `Mid`: half the difference added to the larger (the midpoint when p is the smaller).
fn mid(p: f32, q: f32) -> f32 {
    let mut d = p - q;
    d *= 0.5;
    if p > q { d + p } else { d + q }
}

impl BPoly {
    fn new() -> BPoly {
        let mut t = [Tri::new([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]), Tri::new([0.0, 0.0, 1.0, 1.0, 1.0, 0.0])];
        for x in &mut t {
            x.set_trans(128.0);
        }
        BPoly { t, tex: None, on: true }
    }
    fn load(&mut self, p: [[f32; 2]; 4], tex: Option<&[u8]>) {
        self.tex = tex.map(<[u8]>::to_vec);
        if tex.is_some() {
            self.t[0].set_pos([p[0], p[1], p[2]]);
            self.t[1].set_pos([p[0], p[2], p[3]]);
        }
    }
    fn set_center_pos(&mut self, c: [f32; 2], w: f32, h: f32) {
        let (hw, hh) = (0.5 * w, 0.5 * h);
        self.t[0].set_pos([[c[0] - hw, c[1] - hh], [c[0] - hw, c[1] + hh], [c[0] + hw, c[1] + hh]]);
        self.t[1].set_pos([[c[0] - hw, c[1] - hh], [c[0] + hw, c[1] + hh], [c[0] + hw, c[1] - hh]]);
    }
    fn set_uv(&mut self, u0: f32, v0: f32, u1: f32, v1: f32) {
        let uv = [[u0, v0, u0, v1, u1, v1], [u0, v0, u1, v1, u1, v0]];
        for (t, uv) in self.t.iter_mut().zip(uv) {
            for i in 0..3 {
                t.uv[i][0] = uv[2 * i];
                t.uv[i][1] = -uv[2 * i + 1];
            }
        }
    }
    fn set_color(&mut self, c: [f32; 3]) {
        for t in &mut self.t {
            for v in &mut t.rgb {
                v[..3].copy_from_slice(&c);
            }
        }
    }
    fn set_trans(&mut self, a: f32) {
        for t in &mut self.t {
            t.set_trans(a);
        }
    }
    fn trans(&self) -> f32 {
        self.t[0].rgb[0][3]
    }
    /// `Rotate_Zaxis(s, c)` about the first triangle's middle.
    fn rotate(&mut self, s: f32, c: f32) {
        let cx = mid(self.t[0].vertex[1][0], self.t[0].vertex[2][0]);
        let cy = mid(self.t[0].vertex[0][1], self.t[0].vertex[1][1]);
        let r = [[c, -s], [s, c]];
        let turn = |v: &mut [f32; 4]| {
            let (x, y) = (v[0] - cx, v[1] - cy);
            v[0] = (x * r[0][0] + y * r[0][1]) + cx;
            v[1] = (x * r[1][0] + y * r[1][1]) + cy;
        };
        for i in 0..3 {
            turn(&mut self.t[0].vertex[i]);
        }
        turn(&mut self.t[1].vertex[2]);
        self.t[1].vertex[0] = self.t[0].vertex[0];
        self.t[1].vertex[1] = self.t[0].vertex[2];
    }
    pub fn leaves(&self) -> [Leaf; 2] {
        [self.t[0].leaf(self.on, &self.tex), self.t[1].leaf(self.on, &self.tex)]
    }
}

/// MapCompass.
#[derive(Clone, Debug)]
pub struct Compass {
    tex_w: f32,
    tex_h: f32,
    img: Vec<Option<Vec<u8>>>,
    anchor_w: f32,
    anchor_h: f32,
    pub strip: BPoly,
    pub icons: Vec<BPoly>,
    pub arrows: Vec<BPoly>,
    pulse: f32,
    pulse_down: bool,
}

impl Compass {
    /// CHUD::Init's SetTexture, InitHUD_Compass, SetPos(486, 2, 614, 130) (the screen scale 1),
    /// SetTrans(100). `size`: a texture's size, None for a missing handle.
    pub fn init(size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) -> Compass {
        let (tw, th) = size(STRIP_TEX).map(|(w, h)| (w as f32, h as f32)).unwrap_or((0.0, 0.0));
        let mut img: Vec<Option<Vec<u8>>> = ANCHOR_IMG
            .iter()
            .map(|n| size(n.as_bytes()).map(|_| n.as_bytes().to_vec()))
            .collect();
        if img[10].is_none() {
            img[10] = img[1].clone();
        }
        let (aw, ah) = img[0]
            .as_deref()
            .and_then(size)
            .map(|(w, h)| (w as f32, h as f32))
            .unwrap_or((0.0, 0.0));
        let mut icons = Vec::with_capacity(38);
        let mut arrows = Vec::with_capacity(38);
        for _ in 0..38 {
            let mut a = BPoly::new();
            a.set_uv(-0.01, -0.01, 1.02, 1.02);
            let mut b = a.clone();
            if img[0].is_some() {
                a.load([[0.0; 2]; 4], img[0].as_deref());
                b.load([[0.0; 2]; 4], img[0].as_deref());
                b.set_color(anchor_clr(0));
            }
            icons.push(a);
            arrows.push(b);
        }
        let mut strip = BPoly::new();
        let (cx, cy) = ((486.0 + 614.0) / 2.0, (2.0 + 130.0) / 2.0);
        // m_scale is 0 until SetScale(1) after SetPos: the strip's top and bottom both at the middle
        let (top, bot) = (cy + 0.0 * (2.0 - cy), cy + 0.0 * (130.0 - cy));
        let _ = cx;
        strip.load(
            [[486.0, top], [486.0, bot], [614.0, bot], [614.0, top]],
            size(STRIP_TEX).map(|_| STRIP_TEX),
        );
        strip.set_trans(100.0);
        Compass {
            tex_w: tw,
            tex_h: th,
            img,
            anchor_w: aw,
            anchor_h: ah,
            strip,
            icons,
            arrows,
            pulse: 0.0,
            pulse_down: false,
        }
    }

    /// MapCompass::On / Off as CHUD's (the owner the living local player: on).
    pub fn set_on(&mut self, on: bool) {
        self.strip.on = on;
    }

    /// MapCompass::Tick (single player).
    pub fn tick(&mut self, i: &Input<'_>) {
        let mut look = i.fwd;
        if look[1] != 0.0 {
            look[1] = 0.0;
            normalize(&mut look);
        }
        self.strip.set_center_pos(CENTER, 0.75 * self.tex_w, 0.75 * self.tex_h);
        self.strip.rotate(look[0], look[2]);
        self.pulse += PULSE_SPEED * i.dt * if self.pulse_down { -1.0 } else { 1.0 };
        if self.pulse < PULSE_MIN {
            self.pulse = PULSE_MIN;
            self.pulse_down = false;
        } else if self.pulse > PULSE_MAX {
            self.pulse = PULSE_MAX;
            self.pulse_down = true;
        }
        for k in 0..38 {
            self.icons[k].on = false;
            self.arrows[k].on = false;
        }
        // (dist, slot, override_showme, show_arrow)
        let mut navs: Vec<(i32, usize, bool, bool)> = Vec::new();
        let (sx, sy) = loc_xy(i.maploc);
        for (ii, a) in i.anchors.iter().enumerate().take(38) {
            let Some(a) = a.as_ref().filter(|a| a.enabled) else {
                self.icons[ii].on = false;
                self.arrows[ii].on = false;
                continue;
            };
            let mut ty = a.ty as usize;
            let mut nav = None;
            if (14..38).contains(&ty)
                && let Some(w) = a.maploc
            {
                let (lx, ly) = loc_xy(w);
                navs.push(((sx - lx).abs() + (sy - ly).abs(), ii, false, false));
                nav = Some(navs.len() - 1);
            }
            let icon = &mut self.icons[ii];
            icon.set_trans(if ty != 0 && ty < 14 { self.pulse } else { PULSE_MAX });
            icon.on = true;
            let mut s2a = [a.pos[0] - i.pos[0], 0.0, a.pos[2] - i.pos[2]];
            let dist = normalize(&mut s2a);
            let keep = matches!(ty, 7 | 8 | 12 | 13 | 2 | 3);
            if !keep && dist > DIST_REJECT {
                self.icons[ii].on = false;
                self.arrows[ii].on = false;
                if !(14..38).contains(&ty) {
                    continue;
                }
            }
            let s2a = [-s2a[0], -s2a[1], -s2a[2]];
            let cos_t = s2a[0] * look[0] + s2a[1] * look[1] + s2a[2] * look[2];
            let theta = cos_t.acos();
            // lookDir x unit_y (VU0's outer product, w 1)
            let cross = [
                look[1] * 0.0 - look[2] * 1.0,
                look[2] * 0.0 - look[0] * 0.0,
                look[0] * 1.0 - look[1] * 0.0,
            ];
            let d = s2a[0] * cross[0] + s2a[1] * cross[1] + s2a[2] * cross[2];
            let sin_t = (theta * if d < 0.0 { -1.0 } else { 1.0 }).sin();
            let mut pt = CENTER;
            if ty >= 38 {
                ty = 0;
            }
            if let Some(img) = self.img[ty].clone() {
                self.icons[ii].set_color(a.point.unwrap_or(anchor_clr(ty)));
                self.icons[ii].load([[0.0; 2]; 4], Some(&img));
            }
            let mut fix = dist.abs();
            if fix < 200.0 {
                fix *= 0.005;
            } else {
                fix = 1.0;
            }
            if fix < 1.0 {
                let k = 65.0 * fix;
                pt[0] += k * sin_t;
                pt[1] -= k * cos_t;
                let (w, h) = (self.anchor_w * 1.0, self.anchor_h * 1.0);
                self.icons[ii].set_center_pos(pt, w, h);
                let tr = self.icons[ii].trans() * ((1.0 - fix) + FADE_FLOOR);
                self.icons[ii].set_trans(tr);
                self.arrows[ii].on = false;
                if let Some(n) = nav {
                    navs[n].2 = true;
                }
            } else {
                let keep_pt = pt;
                pt[0] += 50.0 * sin_t;
                pt[1] -= 50.0 * cos_t;
                let (w, h) = (self.anchor_w * 0.6, self.anchor_h * 0.6);
                self.arrows[ii].set_center_pos(pt, w, h);
                self.arrows[ii].rotate(sin_t, cos_t);
                self.arrows[ii].on = true;
                if let Some(n) = nav {
                    navs[n].3 = true;
                }
                let mut pt = keep_pt;
                pt[0] += 64.0 * sin_t;
                pt[1] -= 64.0 * cos_t;
                let (w, h) = (self.anchor_w * 1.2, self.anchor_h * 1.2);
                self.icons[ii].set_center_pos(pt, w, h);
            }
        }
        if !navs.is_empty() {
            let mut cur = 1000;
            let mut idx = None;
            for (k, n) in navs.iter().enumerate() {
                if n.0 < cur {
                    cur = n.0;
                    idx = Some(k);
                }
                if !n.2 {
                    self.icons[n.1].on = false;
                    self.arrows[n.1].on = false;
                }
            }
            if let Some(k) = idx {
                self.icons[navs[k].1].on = true;
                if navs[k].3 {
                    self.arrows[navs[k].1].on = true;
                }
            }
        }
    }

    /// The leaves in draw order: the strip's two triangles, then each slot's icon and arrow.
    pub fn leaves(&self, out: &mut Vec<Leaf>) {
        out.extend(self.strip.leaves());
        for k in 0..38 {
            out.extend(self.icons[k].leaves());
            out.extend(self.arrows[k].leaves());
        }
    }
}

/// CPnt3D::Normalize: the length, the vector scaled by its inverse unless zero.
fn normalize(v: &mut [f32; 3]) -> f32 {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len != 0.0 {
        let inv = 1.0 / len;
        for x in v.iter_mut() {
            *x *= inv;
        }
    }
    len
}

/// (lane hud6) A nav point's anchor type from its name's first letter, 'c' onwards (fts_mission.cpp's
/// FilterNavPointString: types 14-37, else 0).
pub fn nav_type(name: &[u8]) -> u32 {
    let i = name.first().map_or(0, |c| c.to_ascii_lowercase() as i8 as i32) - b'c' as i32;
    if !(0..=23).contains(&i) { 0 } else { i as u32 + 14 }
}

/// A name's bytes up to its NUL (the table's 15-byte names).
fn name_of(b: &[u8]) -> &[u8] {
    let b = &b[..b.len().min(15)];
    &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]
}

/// (lane hud6) The anchors CMission's open makes before any SEAL's (theCompass's order): one per nav
/// point -- `CreateCompassNavPoints` over CAiMaps' second name table (UpdateNameTables: every map's
/// names of kind 1 (`m_15`), the map's index as their map id, sorted by `strncasecmp(.., 15)`), each
/// whose cell has a centre, at it, typed by [`nav_type`], its AI map cell kept -- then `WhoIsTalking`
/// (type 9 at the origin, disabled). With their names.
pub fn mission_anchors(maps: &sim::aimap::AiMaps) -> Vec<(Vec<u8>, Anchor)> {
    let mut navs: Vec<(sim::aimap::Loc, &[u8])> = vec![];
    for (id, m) in maps.maps().enumerate() {
        for ((l, n), k) in m.names.iter().zip(&m.name_kinds) {
            if *k == 1 {
                navs.push((sim::aimap::Loc { map: id as u32, ..*l }, name_of(n)));
            }
        }
    }
    // std::sort with _name_less (strncasecmp over 15 bytes; the names here are at most 15)
    navs.sort_by(|a, b| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()));
    let mut out = vec![];
    for (l, n) in navs {
        if let Some(pos) = maps.cell_center(l) {
            out.push((
                n.to_vec(),
                Anchor {
                    enabled: true,
                    ty: nav_type(n),
                    pos,
                    maploc: Some(l.word()),
                    point: None,
                },
            ));
        }
    }
    out.push((
        b"WhoIsTalking".to_vec(),
        Anchor {
            enabled: false,
            ty: 9,
            pos: [0.0; 3],
            maploc: None,
            point: None,
        },
    ));
    out
}

/// (lane hud6) `CMission::Sample_ExtractionLoc`: map 0's regions of type 1, each's centre cell
/// (`region::GetCenter`: the corner plus half the size, rounded down) through the map's GetCellCenter,
/// an anchor of type 6 ("EXTRACTION LOC") for each that has one. Made after the SEALs' anchors.
pub fn extraction_anchors(maps: &sim::aimap::AiMaps) -> Vec<(Vec<u8>, Anchor)> {
    let Some(m) = maps.map(0) else { return vec![] };
    m.regions
        .iter()
        .filter(|r| r.kind == 1)
        .filter_map(|r| {
            let l = sim::aimap::Loc {
                map: r.loc.map,
                x: r.loc.x + (r.dx >> 1),
                y: r.loc.y + (r.dy >> 1),
            };
            let pos = m.cell_center(l, maps.action_offset)?;
            Some((
                b"EXTRACTION LOC".to_vec(),
                Anchor {
                    enabled: true,
                    ty: 6,
                    pos,
                    maploc: None,
                    point: None,
                },
            ))
        })
        .collect()
}

/// (lane hud6) A teammate's anchor (CZSealBody::CreateCompassAnchor from the AI's init by the SEAL's node
/// name: `able2` type 12 "ABLE", `bravo1` / `bravo2` type 13 "BRAVO"; none for another), its `m_posW`
/// the SEAL's (seal.cpp's tick copies it every frame); the point list's one point never set current.
pub fn teammate_type(node: &[u8]) -> Option<(u32, &'static [u8])> {
    if node.eq_ignore_ascii_case(b"able2") {
        Some((12, b"ABLE"))
    } else if node.eq_ignore_ascii_case(b"bravo1") || node.eq_ignore_ascii_case(b"bravo2") {
        Some((13, b"BRAVO"))
    } else {
        None
    }
}
