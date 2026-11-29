//! The in-mission HUD computed (lane hud): CHUD's per-frame state (Apps/FTS/hud_main.cpp's Init /
//! Tick / On, the units below) from the player's own state, made into the 2D leaves the port's
//! `[hd]` lines record (`ui::hud::Leaf`), so the viewer's drawer (`viewer/src/hud.rs`) builds their
//! packets as it builds the record's. Modelled, single player, the HUD owner the player:
//!
//! - **the ammunition counts** (hud_ammo.cpp's CAmmoDisplay): the backing (`m_poly`, a
//!   C2DBitmapPoly: two C2DPoly triangles), the item's icon (`m_bitmap`, its child), and the head's
//!   children -- the rounds ("%d/%d"), the magazines ("%d MAG%c") and the four fire-mode bitmaps
//!   (SetMags). CHUD::Tick's `HideWeaponInfo` updates them when the kit's `m_weaponinfoChanged` is
//!   taken; every write of that flag is the kit's own (seal_kit.cpp's 18), so this side updates
//!   every frame -- the same counts whenever the flag follows every change, which the records hold.
//!   SetElemsTrans' fade-in (`g_fElemsFadeInTime`: 0 for 1 s, then up over 0.5 s).
//! - **the stance word** (hud_posebitmap.cpp's PoseBitmap): Init's "STAND" at (545, 380), the HUD's
//!   colour; its Tick sets the owner's stance word when the stance changed (the flag taken) and fades
//!   it out at 64 a second. Lanes hud/hud2 had it never ticked -- that was the port: CHUD::Tick calls
//!   it through its table in r0001 (slot 12 of the vtable 0x4056F0: PoseBitmap::Tick 0x221C40), and
//!   clang devirtualised the member call to C2D's empty Tick since hud_main.cpp's view declared none
//!   (decomp 017fac6c2, lane hud5). hd1-hd5 were recorded with the fault: STAND through every stance.
//!
//! Refused (no leaf made, the reason kept): a launcher's grenade mode (the counts of the item its
//! ammunition is), a fire mode past 3 (its own graphic), a zoomed kit (the scope's class: the body's
//! `m_200`, not modelled -- the caller says whether it is zoomed).

use ui::font::Font;
use ui::hud::Leaf;
use ui::string::Str;

/// The HUD's text colour (CHUD::Init: `m_hud_textcolor` 128, 128, 128, 80).
pub const TEXT_COLOR: [f32; 4] = [128.0, 128.0, 128.0, 80.0];
/// `data_004A44E8`: the depth C2DString::Draw(cam) packets at (the record's 65535).
pub const STRING_DEPTH: i32 = 65535;

/// The C2D flag bits the record prints (port_trace_hud.cpp: bit 2 trans, 3 texture, 4 frame alpha, 6 on).
const F_TRANS: u32 = 1 << 2;
const F_TEXTURE: u32 = 1 << 3;
const F_ON: u32 = 1 << 6;

/// What the HUD reads off its owner's kit (CZKit's getters over the selected item).
#[derive(Clone, Debug, PartialEq)]
pub struct KitView {
    /// `GetCurItem()`'s id (`None`: no item).
    pub item: Option<u8>,
    /// GetCurAmmoCount / GetCurMaxAmmoCount / GetCurNumMags / GetCurFireMode.
    pub rounds: i32,
    pub clip: i32,
    pub mags: i32,
    pub fire_mode: i32,
    /// The item's `IconTextureName` (zweapon.rdr; the handle the weapon list's Hookup found).
    pub icon: Option<Vec<u8>>,
    /// `IsUsingScope() || NVG_Enabled()` (the body's zoom class).
    pub zoomed: bool,
}

impl KitView {
    /// The kit's selected item as CZKit's getters read it: `rounds` = m_reloads[sel][m_currentmag[sel]],
    /// `clip` the weapon's Ammo_Capacity, `mags` the magazines with rounds (GetNumMags), the fire
    /// mode. Refused under a launcher's mode (WeaponIsLauncherMode: the ammunition item's counts)
    /// and for a launcher in hand (GetAmmoCount cycles its fire mode).
    pub fn of(kit: &sim::kit::Kit, weapons: &ui::equip::Weapons, zoomed: bool) -> Result<KitView, &'static str> {
        let i = usize::try_from(kit.selected).ok();
        let id = i.and_then(|i| kit.weapons.get(i).copied().flatten()).map(|w| w.id);
        let i = i.unwrap_or(0);
        let reloads = kit.reloads.get(i).copied().unwrap_or([0; 10]);
        Self::parts(
            id,
            kit.fire_modes.get(i).copied().unwrap_or(0),
            kit.cur_mag.get(i).copied().unwrap_or(0),
            &reloads,
            weapons,
            zoomed,
        )
    }

    /// The same off a record's kit line (`[sim] Wk`: each item's id, fire mode, magazine and rounds).
    pub fn of_line(l: &sim::record::KitLine, weapons: &ui::equip::Weapons, zoomed: bool) -> Result<KitView, &'static str> {
        let it = usize::try_from(l.selected).ok().and_then(|i| l.items.get(i));
        let id = it
            .and_then(|it| u8::try_from(it.id).ok())
            .filter(|&id| id != 0 && id != 254 && id != 255);
        match it {
            Some(it) => Self::parts(id, it.fire_mode, it.cur_mag, &it.reloads, weapons, zoomed),
            None => Self::parts(None, 0, 0, &[0; 10], weapons, zoomed),
        }
    }

    fn parts(
        id: Option<u8>,
        mode: i32,
        cur: i32,
        reloads: &[i32; 10],
        weapons: &ui::equip::Weapons,
        zoomed: bool,
    ) -> Result<KitView, &'static str> {
        let Some(id) = id else {
            return Ok(KitView {
                item: None,
                rounds: 0,
                clip: 0,
                mags: 0,
                fire_mode: 0,
                icon: None,
                zoomed,
            });
        };
        if mode > 3 || ui::equip::is_launcher(id) {
            return Err("a launcher's counts (WeaponIsLauncherMode / GetAmmoCount's cycle): not written");
        }
        let rounds = *reloads.get(cur as usize).ok_or("the current magazine past ten")?;
        let def = weapons.get(id).ok_or("the selected item not in the weapon list")?;
        Ok(KitView {
            item: Some(id),
            rounds,
            clip: def.ammo_capacity,
            mags: reloads.iter().filter(|&&r| r > 0).count() as i32,
            fire_mode: mode,
            icon: def.icon.clone(),
            zoomed,
        })
    }

    /// `CurItemHasFiremodeGraphic` (ItemHasFiremodeGraphic: none for the binoculars, grenades,
    /// explosives and the classes 201 and 230).
    fn has_firemode_graphic(&self) -> bool {
        self.item
            .is_some_and(|id| !matches!(ui::equip::id_type(id), 201 | 190 | 230 | 121 | 151))
    }
}

/// A C2DString as the HUD keeps it.
#[derive(Clone, Debug)]
pub struct Text {
    pub on: bool,
    pub s: Str,
}

impl Text {
    /// `Load(scale, s, font, x, y, translate)` (translated by the caller), the HUD's colour.
    fn load(scale: f32, text: &[u8], font: &Font, x: f32, y: f32) -> Text {
        let mut s = Str::load(scale, text, font, x, y);
        s.color = TEXT_COLOR;
        Text { on: true, s }
    }

    pub fn leaf(&self, face: &str) -> Leaf {
        let s = &self.s;
        Leaf::Str {
            reloc: false,
            on: self.on,
            flags: F_TEXTURE | if s.trans { F_TRANS } else { 0 } | if self.on { F_ON } else { 0 },
            num_chars: s.text.len() as i32,
            depth: STRING_DEPTH,
            font: face.to_string(),
            pos: [s.posx, s.posy],
            scale: s.scale,
            scale2: s.scale2,
            off: s.off,
            color: s.color,
            centered: s.centered,
            right: s.right,
            bright: s.bright,
            first_char: s.first_char as u32,
            spacing: s.spacing,
            length: s.length.unwrap_or(0.0),
            num_lines: s.num_lines.unwrap_or(0),
            short_length: s.short_length.unwrap_or(0),
            charwidth: s.charwidth.unwrap_or(0.0),
            ty: 0,
            text: s.text.clone(),
        }
    }
}

/// A C2DBitmap as the HUD keeps it (the handle by name; its texture's size from the caller).
#[derive(Clone, Debug)]
pub struct Bmp {
    pub on: bool,
    pub b: ui::bitmap::Bitmap,
    pub texture: Option<Vec<u8>>,
}

impl Default for Bmp {
    fn default() -> Self {
        Bmp {
            on: true,
            b: ui::bitmap::Bitmap::default(),
            texture: None,
        }
    }
}

impl Bmp {
    /// `Load(x, y, handle)`: the handle kept; placed at the texture's size when it has one (else
    /// not moved: TEXTURE_MISSING).
    pub(crate) fn load(&mut self, x: f32, y: f32, tex: Option<&[u8]>, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        self.texture = tex.map(<[u8]>::to_vec);
        if let Some((w, h)) = tex.and_then(size) {
            self.b.x = x as i32;
            self.b.y = y as i32;
            self.b.w = w;
            self.b.h = h;
        }
    }

    /// `SetUV(u0, v0, u1, v1)`: v counts down.
    pub(crate) fn set_uv(&mut self, u0: f32, v0: f32, u1: f32, v1: f32) {
        self.b.uv = [[u0, -v0, 0.0, 0.0], [u1, -v1, 1.0, 0.0]];
    }

    pub(crate) fn leaf(&self) -> Leaf {
        let b = &self.b;
        Leaf::Bitmap {
            on: self.on,
            first: true,
            flags: F_TEXTURE | if b.trans { F_TRANS } else { 0 } | if self.on { F_ON } else { 0 },
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
            prim: b.prim,
            rgb: b.rgb,
            uv: b.uv,
            texture: self.texture.as_ref().map(|t| String::from_utf8_lossy(t).into_owned()),
            m: None,
        }
    }
}

/// A textured C2DPoly triangle (C2DBitmapPoly's halves).
#[derive(Clone, Debug)]
pub struct Tri {
    pub prim: u32,
    pub trans: bool,
    pub rgb: [[f32; 4]; 3],
    pub uv: [[f32; 4]; 3],
    pub vertex: [[f32; 4]; 3],
}

impl Tri {
    /// The constructor (grey, opaque, the default corners) and C2DBitmapPoly's SetUV for its half.
    pub(crate) fn new(uv: [f32; 6]) -> Tri {
        let mut t = Tri {
            prim: 3 | 0x10 | 0x40,
            trans: true,
            rgb: [[128.0, 128.0, 128.0, 128.0]; 3],
            uv: [[0.0, 0.0, 1.0, 0.0], [1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, 0.0]],
            vertex: [
                [-6.3e-05, -4.6e-05, 0.0001, 1.0],
                [-3e-05, -2e-05, 0.0001, 1.0],
                [-3e-05, -2e-05, 0.0001, 1.0],
            ],
        };
        for i in 0..3 {
            t.uv[i][0] = uv[2 * i];
            t.uv[i][1] = -uv[2 * i + 1];
        }
        t
    }

    pub(crate) fn set_pos(&mut self, p: [[f32; 2]; 3]) {
        for i in 0..3 {
            self.vertex[i][0] = p[i][0];
            self.vertex[i][1] = p[i][1];
        }
    }

    /// `C2DPoly::SetTrans`.
    pub(crate) fn set_trans(&mut self, a: f32) {
        for c in &mut self.rgb {
            c[3] = a;
        }
        if self.trans && a == 128.0 {
            self.trans = false;
            self.prim &= !0x40;
        }
        if !self.trans {
            self.trans = true;
            self.prim |= 0x40;
        }
    }

    pub(crate) fn leaf(&self, on: bool, tex: &Option<Vec<u8>>) -> Leaf {
        Leaf::Poly {
            on,
            flags: F_TEXTURE | if self.trans { F_TRANS } else { 0 } | if on { F_ON } else { 0 },
            prim: self.prim,
            rgb: self.rgb,
            uv: self.uv,
            vertex: self.vertex,
            texture: tex.as_ref().map(|t| String::from_utf8_lossy(t).into_owned()),
        }
    }
}

/// hud_ammo.cpp's placements: the backing's corner and size, the captions' and the bitmap's x.
const POLY: [f32; 4] = [-10.0, 364.0, 170.0, 75.0];
const AMMO_X: f32 = 15.0;
const MAGS_X: f32 = 95.0;
const BITMAP_X: f32 = 20.0;
const TEXT_Y: f32 = 18.0 + 364.0;
const MAG_X: f32 = AMMO_X - 5.0;
const MAG_Y: f32 = 58.0 + 364.0;
const BITMAP_Y: f32 = 25.0 + 364.0;
const BACK_TEX: &[u8] = b"newweapnbkrnd.tif";
const MAG_TEX: &[u8] = b"firemode.tif";

/// CAmmoDisplay.
#[derive(Clone, Debug)]
pub struct Ammo {
    pub poly_on: bool,
    pub tris: [Tri; 2],
    pub back: Option<Vec<u8>>,
    pub bitmap: Bmp,
    pub head_on: bool,
    pub ammo: Text,
    pub mags: Text,
    pub bitmaps: [Bmp; 4],
    /// The unit's statics: the magazines' texture past three, the mode last shown (-1 none), the
    /// magazines' string shown.
    last_tex: Option<Vec<u8>>,
    last_mode: i32,
    mags_shown: bool,
}

impl Ammo {
    /// `CAmmoDisplay::Init`.
    pub fn init(font: &Font, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) -> Ammo {
        let back = size(BACK_TEX).map(|_| BACK_TEX.to_vec());
        let [x, y, w, h] = POLY;
        let mut tris = [Tri::new([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]), Tri::new([0.0, 0.0, 1.0, 1.0, 1.0, 0.0])];
        tris[0].set_trans(128.0);
        tris[1].set_trans(128.0);
        if back.is_some() {
            tris[0].set_pos([[x, y], [x, y + h], [x + w, y + h]]);
            tris[1].set_pos([[x, y], [x + w, y + h], [x + w, y]]);
        }
        let mut bitmap = Bmp::default();
        bitmap.load(BITMAP_X, BITMAP_Y, back.as_deref(), size);
        let mut bitmaps: [Bmp; 4] = Default::default();
        for (i, b) in bitmaps.iter_mut().enumerate() {
            b.set_uv(0.01, 0.0, 1.0, 1.0);
            b.b.set_color(128.0, 128.0, 128.0);
            b.load(AMMO_X + 36.0 * i as f32, MAG_Y, Some(MAG_TEX), size);
        }
        Ammo {
            poly_on: true,
            tris,
            back,
            bitmap,
            head_on: true,
            ammo: Text::load(0.9, b"AMMO", font, AMMO_X, TEXT_Y),
            mags: Text::load(0.9, b"MAGS", font, MAGS_X, TEXT_Y),
            bitmaps,
            last_tex: None,
            last_mode: -1,
            mags_shown: false,
        }
    }

    /// `SetMags`.
    fn set_mags(&mut self, mags: i32, tex: Option<Vec<u8>>, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        let lit = match mags as u8 {
            1 => 1,
            2 => 3,
            3 => 4,
            _ => 0,
        };
        for (i, b) in self.bitmaps.iter_mut().enumerate() {
            b.on = i < lit;
        }
        let mut own = true;
        if lit == 0 && tex.is_some() {
            self.bitmaps[0].on = true;
            own = false;
        }
        let t = if own { Some(MAG_TEX.to_vec()) } else { tex };
        self.bitmaps[0].load(MAG_X, MAG_Y, t.as_deref(), size);
    }

    /// `On` (single player, the owner the player).
    pub fn on(&mut self, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        self.poly_on = true;
        self.head_on = true;
        self.set_mags(self.last_mode, self.last_tex.clone(), size);
        self.mags.on = self.mags_shown;
    }

    /// (lane hud3) `Off`: the poly, the head and the four bitmaps off (the strings' own flags kept).
    pub fn off(&mut self) {
        self.poly_on = false;
        self.head_on = false;
        for b in &mut self.bitmaps {
            b.on = false;
        }
    }

    /// `SetTrans`.
    pub fn set_trans(&mut self, trans: f32) {
        self.tris[0].set_trans(76.8 * trans);
        self.tris[1].set_trans(76.8 * trans);
        let t = 128.0 * trans;
        self.bitmap.b.set_trans(t);
        self.ammo.s.color[3] = trans * TEXT_COLOR[3];
        self.mags.s.color[3] = trans * TEXT_COLOR[3];
        for b in &mut self.bitmaps {
            b.b.set_trans(t);
        }
    }

    /// `Update`: the counts from the owner's kit.
    pub fn update(&mut self, k: &KitView, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) -> Result<(), &'static str> {
        let hide = !self.poly_on || k.zoomed || k.item.is_none();
        self.ammo.s.text = format!("{}/{}", k.rounds, k.clip).into_bytes();
        let left = k.mags - 1;
        if left <= 0 || hide {
            self.mags.on = false;
            self.mags_shown = false;
        } else {
            self.mags.s.text = format!("{} MAG{}", left, if left != 1 { 'S' } else { ' ' }).into_bytes();
            self.mags.on = true;
            self.mags_shown = true;
        }
        if k.item == Some(11) && !hide {
            self.ammo.on = false;
            self.mags.on = false;
            for b in &mut self.bitmaps {
                b.on = false;
            }
            self.last_tex = None;
            self.last_mode = -1;
        } else if k.has_firemode_graphic() && !hide {
            if k.fire_mode > 3 {
                return Err("a fire mode past 3 (GetFiremodeGraphic): not written");
            }
            self.set_mags(k.fire_mode, None, size);
            self.last_mode = k.fire_mode;
            self.last_tex = None;
            self.ammo.on = true;
        } else {
            for b in &mut self.bitmaps {
                b.on = false;
            }
            self.last_tex = None;
            self.last_mode = -1;
        }
        self.bitmap.load(BITMAP_X, BITMAP_Y, k.icon.as_deref(), size);
        Ok(())
    }

    /// The leaves in draw order: the backing's triangles and its child, then the head's children.
    pub fn leaves(&self, face: &str, out: &mut Vec<Leaf>) {
        if self.poly_on {
            for t in &self.tris {
                out.push(t.leaf(true, &self.back));
            }
            out.push(self.bitmap.leaf());
        }
        if self.head_on {
            out.push(self.ammo.leaf(face));
            out.push(self.mags.leaf(face));
            for b in &self.bitmaps {
                out.push(b.leaf());
            }
        }
    }
}

/// PoseBitmap (the single player's place).
#[derive(Clone, Debug)]
pub struct Pose {
    pub on: bool,
    pub text: Text,
    pub trans: f32,
}

impl Pose {
    /// `Init` and ReInit's `SetPose(POSE_STAND)`.
    pub fn init(font: &Font, translate: &dyn Fn(&[u8]) -> Vec<u8>) -> Pose {
        let mut p = Pose {
            on: true,
            text: Text::load(0.765, &translate(b"stand"), font, 0.0, 0.0),
            trans: 127.0,
        };
        p.set_pose(0, translate);
        p
    }

    /// `SetPose`.
    pub fn set_pose(&mut self, stance: i32, translate: &dyn Fn(&[u8]) -> Vec<u8>) {
        self.trans = 127.0;
        let word: &[u8] = match stance as u8 {
            0 => b"STAND",
            1 => b"CROUCH",
            2 => b"PRONE",
            _ => return,
        };
        self.text.s.text = translate(word);
        self.text.s.posx = 545.0;
        self.text.s.posy = 380.0;
    }

    /// `Tick`: `changed` the owner's StanceChanged() (taken: the caller clears the flag).
    pub fn tick(&mut self, changed: bool, stance: i32, dt: f32, translate: &dyn Fn(&[u8]) -> Vec<u8>) {
        if changed {
            self.set_pose(stance, translate);
        } else if self.trans > 0.0 {
            self.trans -= 64.0 * dt;
            if self.trans < 0.0 {
                self.trans = 0.0;
            }
            self.text.s.color[3] = self.trans;
        }
    }

    pub fn leaves(&self, face: &str, out: &mut Vec<Leaf>) {
        if self.on {
            out.push(self.text.leaf(face));
        }
    }
}

/// The HUD's computed parts and the frame's state they share.
#[derive(Clone, Debug)]
pub struct Hud {
    pub face: String,
    pub ammo: Ammo,
    pub pose: Pose,
    /// `g_fElemsFadeInTime` (CHUD::Init: 0; -1 once done; hd1's fade-in agrees from the mission's first
    /// ticked frame). SwitchToCompassMap restarts it (the full-screen map's close: `restart_fade`, the
    /// caller's -- the map is not modelled).
    pub fade_in: f32,
    pub refused: Option<&'static str>,
    /// Lane hud2: theMission's message queues in CHUD::Init's Add2D order -- m_messages (messages.rdr),
    /// m_messages3 (small_messages.rdr), m_messages2 (subtitles.rdr); empty until `init_queues`. Never
    /// ticked (CHUD::Tick's calls bind to C2D's empty Tick: `client::hudmsg`).
    pub queues: Vec<crate::hudmsg::Queue>,
    /// (lane hud3) a menu state other than none (a mission camera playing, the pause menu open):
    /// CHUD::Tick's `On()` arm does not run -- the caller's, with [`Hud::off`] / [`Hud::on`] at its edges.
    pub menu_up: bool,
    /// (lane hud4) BitmapReticule's modelled part (`None` until [`Hud::init_reticle`]) and the kit's
    /// reticle state it reads (CZKit::TickReticule / Recoil, `crate::hudret::Spread`: the constructor's 0s).
    pub ret: Option<crate::hudret::Reticule>,
    pub spread: crate::hudret::Spread,
    /// (lane hud4) A knock's offsets were left unclamped (Recoil's clamp needs the camera's GetZ of the
    /// aim point and the eye: not computed here) -- said once by the caller.
    pub knock_unclamped: bool,
    /// (lane hud4) `m_bitmap`'s leaf as the last HudTick left it.
    pub ret_bitmap: Option<Leaf>,
    /// (lane hud4) BitmapReticule's groups on (CHUD::On for the owner the player, CHUD::Off).
    pub ret_on: bool,
    /// (lane hud6) MapCompass (`None` until [`Hud::init_compass`]) and whether CHUD's On / Off left it on
    /// (MapCompass::Off: the strip and the anchors' list off).
    pub compass: Option<crate::hudcompass::Compass>,
    pub compass_on: bool,
    /// (lane hud6) CTeamNames' bars and dots (`None` until [`Hud::init_team`]), on by CHUD::On for a living
    /// owner, off by CHUD::Off.
    pub team: Option<crate::hudteam::Team>,
    pub team_on: bool,
    /// (lane ai31) CLetterBox, the piggyback lines and their clock, the death camera's flashes
    /// (`crate::huddeath`).
    pub letterbox: crate::huddeath::Letterbox,
    pub piggy: crate::huddeath::Piggyback,
    pub flashes: Vec<crate::huddeath::Flash>,
}

/// (lane hud4) What the reticle reads off the player's ticks since the HUD's last (`sim::play::Frame`'s
/// `ret_in` and `recoils`, each with its dT), the kit as the last left it, and the body's zoom state.
pub struct RetFrame<'a> {
    pub ticks: &'a [(Option<sim::play::RetIn>, Vec<i32>, f32)],
    pub kit: &'a sim::kit::Kit,
    pub zoom_state: i8,
    /// (lane hud6) each tick's Recoil clamp scales (`hudret::knock_lim`; `ticks`' order; missing or `None`:
    /// unclamped, said)
    pub lims: &'a [Option<(f32, f32)>],
}

/// One frame's inputs: the owner's stance (`m_desiredState`) and whether it changed.
pub struct Owner<'a> {
    pub desired_state: i32,
    pub stance_changed: &'a mut bool,
    pub kit: Result<KitView, &'static str>,
}

impl Hud {
    /// CHUD::Init's parts this side models, in its order (the font CHUD::Init loads: font_text_01).
    pub fn init(font: &Font, face: &str, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>, translate: &dyn Fn(&[u8]) -> Vec<u8>) -> Hud {
        let pose = Pose::init(font, translate);
        let mut ammo = Ammo::init(font, size);
        // Init's end: ZoomOut (the counts on and updated, the stance on) and SetElemsTrans' clock
        ammo.on(size);
        Hud {
            face: face.to_string(),
            ammo,
            pose,
            fade_in: 0.0,
            refused: None,
            queues: vec![],
            menu_up: false,
            ret: None,
            spread: Default::default(),
            knock_unclamped: false,
            ret_bitmap: None,
            ret_on: true,
            compass: None,
            compass_on: true,
            team: None,
            team_on: true,
            letterbox: Default::default(),
            piggy: crate::huddeath::Piggyback::init(font),
            flashes: vec![],
        }
    }

    /// (lane hud6) CHUD::Init's MapCompass (SetTexture, InitHUD_Compass, SetPos, SetTrans).
    pub fn init_compass(&mut self, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        self.compass = Some(crate::hudcompass::Compass::init(size));
    }

    /// (lane hud6) CTeamNames::Init's bars and dots: `rows[i]` a SEAL found for row i (SetupTeamNameEntry).
    pub fn init_team(&mut self, rows: [bool; 4], size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        self.team = Some(crate::hudteam::Team::init(rows, size(b"hud_satchel.tif").is_some()));
    }

    /// (lane hud6) CHUD::Tick's MapCompass::Tick on the frame's reads (nothing while off: its Tick runs,
    /// its leaves are not drawn).
    pub fn tick_compass(&mut self, i: &crate::hudcompass::Input<'_>) {
        if let Some(c) = self.compass.as_mut() {
            c.tick(i);
        }
    }

    /// (lane hud6) CHUD::Tick's `m_teamnames.Tick(dT)` (virtual in r0001: CTeamNames::Tick) on each row's
    /// SEAL, then SetElemsTrans' SetOpacity under the fade-in -- [`Hud::tick`] runs the fade after: call
    /// this first.
    pub fn tick_team(&mut self, rows: &[Option<crate::hudteam::Row>; 4], dt: f32) {
        if let Some(t) = self.team.as_mut() {
            t.tick(rows, dt);
        }
    }

    /// CHUD::Init's three queue Inits over CMission::Init's rdrs (messages.rdr, small_messages.rdr,
    /// subtitles.rdr, in that order); `tex` whether a texture handle by that name exists.
    pub fn init_queues(&mut self, font: &Font, rdrs: [Option<&gamez::rdr::Value>; 3], tex: &dyn Fn(&[u8]) -> bool) {
        self.queues = rdrs
            .iter()
            .map(|r| {
                let mut q = crate::hudmsg::Queue::default();
                q.init(font, *r, tex);
                q
            })
            .collect();
    }

    /// A MESSAGE command's line (zAnimMessageTick: theMission.m_messages, MSGTYPE_PLAYER, its centring,
    /// time 0, its scale), the text as GetString or the anim's name gave it.
    pub fn add_message(&mut self, text: &[u8], centered: bool, scale: f32, font: &Font, translate: &dyn Fn(&[u8]) -> Vec<u8>) {
        if let Some(q) = self.queues.first_mut()
            && let Err(e) = q.add(text, 0, centered, 0, scale, font, translate)
        {
            self.refused.get_or_insert(e);
        }
    }

    /// (lane hud4) BitmapReticule::Init's modelled part (CHUD::Init's).
    pub fn init_reticle(&mut self, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        self.ret = Some(crate::hudret::Reticule::init(size));
    }

    /// (lane hud4) The frame's reticle: the kit's TickReticule (PrePostTick's kit Tick) on the frame's
    /// reads, each Recoil after it, then CHUD::Tick's BitmapReticule::HudTick on the kit's state. A turret
    /// or a zoom past first person is refused (the scope and NVG lenses are not written).
    pub fn tick_reticle(&mut self, f: RetFrame<'_>, weapons: &ui::equip::Weapons, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        let Some(ret) = self.ret.as_mut() else { return };
        if f.zoom_state > 1 || f.zoom_state < 0 {
            self.refused
                .get_or_insert("the reticle zoomed past first person (scope, NVG, binoculars): not written");
            return;
        }
        let item = usize::try_from(f.kit.selected)
            .ok()
            .and_then(|i| f.kit.weapons.get(i).copied().flatten())
            .map(|w| w.id);
        let w = item.and_then(|id| weapons.get(id));
        for (k, (ri, recoils, dt)) in f.ticks.iter().enumerate() {
            let lim = f.lims.get(k).copied().flatten();
            let Some(ri) = ri else { continue };
            if ri.stance < 0 {
                self.refused
                    .get_or_insert("GetStance(true) under 0 (the TargetMods' index): not written");
                continue;
            }
            // (lane pplayer11) CZFTSWeapon::TargetMods(i): past 2 (the dive's air, state 6) the standing mods
            let st = if ri.stance > 2 { 0 } else { ri.stance as usize };
            let mods = w.map(|w| (&w.target_mods[st], ui::equip::id_type(w.id)));
            let m = crate::hudret::Motion {
                vel_m: ri.vel_m,
                vel_r: ri.vel_r,
                m_60: ri.m_60,
                airborne: ri.airborne,
                m_1350: ri.m_1350,
            };
            self.spread.tick(mods, &m, *dt);
            if let Some(w) = w {
                for &b in recoils {
                    if !self.spread.recoil(w, &w.target_mods[st], b, false, lim) {
                        self.knock_unclamped = true;
                    }
                }
            }
        }
        let k = self.spread.ret([0.0, 0.0]);
        ret.hud_tick(&k, crate::hudret::reticule_of(item), f.zoom_state == 0, size);
        self.ret_bitmap = ret.bitmap_leaf(size);
        if let Some(r) = ret.refused.take() {
            self.refused.get_or_insert(r);
        }
    }

    /// (lane hud5) CHUD::Tick's queue Ticks (`theMission.m_messages`, `m_messages3`, `m_messages2`; the
    /// chat line m_messages4 is not modelled): virtual calls in r0001 (C2DMessage_Q::Tick, the vtable
    /// 0x4063B0's slot 12) -- the queues type, fade, scroll and drop. The port's records before decomp
    /// 017fac6c2 (hd1-hd5) never ticked them (its devirtualised call): held there by not calling this.
    pub fn tick_queues(&mut self, dt: f32, font: &Font) {
        for i in [0, 1, 2] {
            if let Some(q) = self.queues.get_mut(i) {
                q.tick(dt, font);
            }
        }
    }

    /// `SwitchToCompassMap`'s `g_fElemsFadeInTime = 0`.
    pub fn restart_fade(&mut self) {
        self.fade_in = 0.0;
    }

    /// (lane hud3) `CHUD::On` (single player, the owner the player) on the modelled parts: the stance
    /// word, the counts (CAmmoDisplay::On: nothing for a dead player), m_messages, and m_messages3 only
    /// for a living player (m_messages4 is not modelled; m_messages2, the subtitles, is no part of it).
    pub fn on(&mut self, alive: bool, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>) {
        if alive {
            self.ammo.on(size);
        }
        self.pose.on = true;
        self.ret_on = true;
        // (lane hud6) m_teamnames On for a living owner, Off for a dead one (single player); MapCompass::On
        self.team_on = alive;
        self.compass_on = true;
        if let Some(c) = self.compass.as_mut() {
            c.set_on(true);
        }
        if alive && let Some(q) = self.queues.get_mut(1) {
            q.on = true;
        }
        if let Some(q) = self.queues.get_mut(0) {
            q.on = true;
        }
    }

    /// (lane hud3) `CHUD::Off` on the modelled parts: the stance word, the counts, m_messages and
    /// m_messages3 off -- the mission cameras' PlayCamera and the pause menu call it (record hd4's
    /// `[hd] N` callers); CHUD::Tick's own `On()` arm brings them back once the menu state is none.
    pub fn off(&mut self) {
        self.pose.on = false;
        // BitmapReticule::Off: its three groups (the pause test's OnPauseTest group 1 is not modelled)
        self.ret_on = false;
        self.ammo.off();
        // (lane hud6) m_teamnames.Off, m_mapcompass.Off
        self.team_on = false;
        self.compass_on = false;
        if let Some(c) = self.compass.as_mut() {
            c.set_on(false);
        }
        for i in [0, 1] {
            if let Some(q) = self.queues.get_mut(i) {
                q.on = false;
            }
        }
    }

    /// (lane hud3) CHUD::Tick's `data_00408F08 && !owner->m_socom2_e1_4` arm (the owner alive last
    /// Tick, not now): m_messages and m_messages3 off (off the network).
    /// (lane ai31) `owner_is_player` (GetHUDOwner() == ftsGetPlayer(): the death camera may follow another SEAL, the
    /// killer, which may die in turn): the piggyback lines' clock started again (`m_socom2_1a0e8 = 0`).
    pub fn owner_died(&mut self, owner_is_player: bool) {
        for i in [0, 1] {
            if let Some(q) = self.queues.get_mut(i) {
                q.on = false;
            }
        }
        if owner_is_player {
            self.piggy.clock = 0.0;
        }
    }

    /// (lane ai31) CHUD::Tick for the player dead, off the network, the owner the player (its `m_socom2_e1_4`
    /// down): the piggyback clock; with no menu up SetupSpectatingText (`killed_by` GetString(0xec4f), `name` the
    /// killer's display name -- `None`: no such entity), then Off() and AddLetterbox; the letterbox's Tick; and on
    /// a frame the HUD's owner died (`owner_died`: data_00408F08 still up, the owner's flag down -- `Some(true)` the
    /// owner the player) the owner-died arm. The rest of the Tick (the stance word's, the counts', the fade-in) draws
    /// nothing once Off() ran: not run here.
    pub fn dead_tick(&mut self, menu_none: bool, killed_by: &[u8], name: Option<&[u8]>, owner_died: Option<bool>, dt: f32) {
        self.piggy.tick_clock(dt);
        if menu_none {
            self.piggy.spectating(killed_by, name);
            self.off();
            self.letterbox.add();
        }
        self.letterbox.tick(dt);
        if let Some(p) = owner_died {
            self.owner_died(p);
        }
    }

    /// (lane ai31) `CHUD::Flash` (the death camera's): a flash added to m_FlashFXVector.
    pub fn flash(&mut self, min: f32, color: [f32; 3], fadeout: f32, fade: f32, fadein: f32) {
        self.flashes.push(crate::huddeath::Flash::new(min, color, fadeout, fade, fadein));
    }

    /// (lane ai31) CCoreState::Tick's `m_FlashFXVector.Tick(dT)` (after the HUD's phases, the game not paused).
    pub fn tick_flashes(&mut self, dt: f32) {
        for f in &mut self.flashes {
            f.tick(dt);
        }
    }

    /// CHUD::Tick for a living player who owns the HUD, no menu up: On(), the stance word's tick,
    /// HideWeaponInfo's update, the elements' fade-in.
    pub fn tick(&mut self, o: Owner<'_>, dt: f32, size: &dyn Fn(&[u8]) -> Option<(i32, i32)>, translate: &dyn Fn(&[u8]) -> Vec<u8>) {
        // (lane ai31) the piggyback lines' clock (stopped while alive unless a death started it)
        self.piggy.tick_clock(dt);
        // On() (menu state none): the stance on, the counts On, m_messages and m_messages3 on; RemoveLetterbox,
        // the piggyback lines off
        if !self.menu_up {
            self.on(true, size);
            self.letterbox.remove();
            self.piggy.off();
        }
        self.letterbox.tick(dt);
        // m_poseBitmap.Tick (lane hud5: a virtual call in r0001 -- PoseBitmap::Tick, the vtable 0x4056F0's
        // slot 12; the port's earlier records devirtualised it to C2D's empty Tick): the flag taken
        self.pose.tick(*o.stance_changed, o.desired_state, dt, translate);
        *o.stance_changed = false;
        match o.kit {
            Ok(k) => {
                if let Err(e) = self.ammo.update(&k, size) {
                    self.refused.get_or_insert(e);
                }
            }
            Err(e) => {
                self.refused.get_or_insert(e);
            }
        }
        if self.fade_in >= 0.0 {
            self.fade_in += dt;
            let t = if self.fade_in <= 1.0 {
                0.0
            } else if self.fade_in < 1.5 {
                2.0 * (self.fade_in - 1.0)
            } else {
                1.0
            };
            self.ammo.set_trans(t);
            if let Some(team) = self.team.as_mut() {
                team.set_opacity(t);
            }
            if self.fade_in > 1.5 {
                self.fade_in = -1.0;
            }
        }
    }

    /// The frame's leaves: phase 12's mark, 13's with the counts (the end of its list), 14's with
    /// the stance word.
    pub fn leaves(&self) -> Vec<Leaf> {
        let mut out = vec![Leaf::Phase(12), Leaf::Phase(13)];
        // (lane hud4) the reticle -- m_bitmap, the four corners -- first in phase 13's list (hd4's order)
        if let Some(r) = self.ret.as_ref().filter(|_| self.ret_on) {
            if let Some(b) = self.ret_bitmap.clone() {
                out.push(b);
            }
            r.leaves(&mut out);
        }
        for q in &self.queues {
            q.draw(&self.face, &mut out);
        }
        // (lane hud6) the compass and the team panel (their place in the list not held to a record: the
        // leaves are, by `hud_compass` / `hud_team`)
        if let Some(c) = self.compass.as_ref().filter(|_| self.compass_on) {
            c.leaves(&mut out);
        }
        if let Some(t) = self.team.as_ref().filter(|_| self.team_on) {
            t.leaves(&mut out);
        }
        self.ammo.leaves(&self.face, &mut out);
        out.push(Leaf::Phase(14));
        // (lane ai31) the letterbox (its bars while on) and the piggyback lines, ahead of the stance word (cb-die-1's
        // phase 14)
        self.letterbox.leaves(&mut out);
        self.piggy.leaves(&self.face, &mut out);
        self.pose.leaves(&self.face, &mut out);
        // (lane ai31) the flashes that are on, after the phases (CFlashFXVector::Draw)
        for f in self.flashes.iter().filter(|f| f.bmp.on) {
            out.push(f.bmp.leaf());
        }
        out
    }
}
