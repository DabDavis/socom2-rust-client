//! The team panel's bars and dots computed (lane hud5): hud_teamnames.cpp's CTeamNames -- each row's
//! CHealthBar (hud_healthbar.cpp: three untextured C2DBitmaps -- the health left, the rest, the part
//! just lost draining after its pause) and its satchel dot (`hud_satchel.tif`, on while the SEAL holds
//! the satchel's ammunition, item 152), placed by Init on `RowY(i)` and ticked every CHUD::Tick.
//!
//! **The panel ticks in r0001**: CHUD::Tick calls `m_teamnames.Tick` through its table (slot 12, the
//! vtable 0x405680's CTeamNames::Tick 0x220D00); the port devirtualised the call to C2D's empty Tick
//! (hud_main.cpp's view declared none) and its bars never left (0, 0) -- hd4. Decomp 2026-11-22 (lane
//! hud5) declares the override under Z_PORT; hd6 is the record after it.
//!
//! Single player only (the network game's dead test is not taken). Not modelled here (said): the names
//! and the orders (CHudBrightText strings), the dividers, the backing, the brackets.

use ui::hud::Leaf;

/// `data_003E2FF8`: the HUD's bottom block's top.
pub const BLOCK_TOP: f32 = 364.0;
/// `data_003E3000`: the HUD's bitmaps' alpha.
pub const BITMAP_TRANS: f32 = 76.8;
const HEALTH_CLR: [f32; 3] = [0.0, 128.0, 64.0];
const FLASH_CLR: [f32; 3] = [128.0, 128.0, 128.0];
const REST_CLR: [f32; 3] = [128.0, 64.0, 64.0];
const LOST_CLR: [f32; 3] = [128.0, 128.0, 64.0];
const LOST_TRANS: f32 = 128.0;
const FLASH_SPEED: f32 = 3.0;
const DRAIN_DELAY: f32 = 0.6;
const SATCHEL_TEX: &[u8] = b"hud_satchel.tif";

/// `CTeamNames::RowY(i)`.
pub fn row_y(i: usize) -> f32 {
    BLOCK_TOP + 15.0 + 15.0 * i as f32 + if i < 2 { 0.0 } else { 9.0 }
}

/// An untextured (or textured) C2DBitmap as the record prints it.
#[derive(Clone, Debug)]
pub struct Plain {
    pub on: bool,
    pub b: ui::bitmap::Bitmap,
    pub texture: Option<Vec<u8>>,
}

impl Plain {
    pub fn new(textured: bool) -> Plain {
        let mut b = ui::bitmap::Bitmap::default();
        if !textured {
            b.prim &= !0x10;
        }
        Plain {
            on: true,
            b,
            texture: None,
        }
    }
    fn set_pos(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        self.b.x = x1;
        self.b.y = y1;
        self.b.w = x2.wrapping_sub(x1);
        self.b.h = y2.wrapping_sub(y1);
    }
    pub fn leaf(&self) -> Leaf {
        let b = &self.b;
        Leaf::Bitmap {
            on: self.on,
            first: true,
            flags: if b.prim & 0x10 != 0 { 1 << 3 } else { 0 } | if b.trans { 1 << 2 } else { 0 } | if self.on { 1 << 6 } else { 0 },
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

/// CHealthBar (not centred; m_flash only from a rise, which `Update` never sets single player).
#[derive(Clone, Debug)]
pub struct HealthBar {
    health: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    pub bm: [Plain; 3],
    flash: u8,
    draining: u8,
    delay: f32,
    drainend: f32,
    drainx: f32,
    drainw: f32,
    owner: Option<usize>,
}

impl HealthBar {
    fn new() -> HealthBar {
        let mut bm = [Plain::new(false), Plain::new(false), Plain::new(false)];
        for (b, (c, t)) in bm.iter_mut().zip([(HEALTH_CLR, 78.6), (REST_CLR, 78.6), (LOST_CLR, 0.0)]) {
            b.b.set_color(c[0], c[1], c[2]);
            b.b.set_trans(t);
        }
        HealthBar {
            health: -1.0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            bm,
            flash: 0,
            draining: 0,
            delay: 0.0,
            drainend: 0.0,
            drainx: 0.0,
            drainw: 0.0,
            owner: None,
        }
    }

    /// `Update(owner, true)` off the network: `owner` the SEAL's identity, `health` its m_health.
    pub fn update(&mut self, owner: Option<usize>, health: f32) {
        let health = if owner.is_some() { health } else { 0.0 };
        let mut reset = false;
        let mut fell = false;
        if self.owner != owner {
            reset = true;
        } else if owner.is_some() {
            if self.health < health {
                reset = true;
            } else if self.health > health {
                fell = true;
            }
        }
        if self.x != self.bm[0].b.x as f32 || self.y != self.bm[0].b.y as f32 {
            fell = true;
            if self.draining != 0 {
                self.drainx = self.x;
                self.drainx += self.w * self.health;
            }
        }
        self.bm[1].b.set_color(REST_CLR[0], REST_CLR[1], REST_CLR[2]);
        if reset || fell {
            let (x, y) = (self.x, self.y);
            let top = y as i32;
            let right = (x + self.w * health) as i32;
            self.bm[0].set_pos(x as i32, top, right, (y + self.h) as i32);
            self.bm[1].set_pos(right, top, (x + self.w) as i32, (y + self.h) as i32);
            if fell {
                if self.draining == 0 {
                    self.bm[2].set_pos(right, top, (x + self.w * self.health) as i32, (y + self.h) as i32);
                    self.draining = 1;
                } else {
                    let end = x + self.w * health;
                    self.drainw += self.drainx - end;
                    self.drainx = end;
                    self.bm[2].set_pos(
                        self.drainx as i32,
                        self.y as i32,
                        (self.drainx + (self.drainw - self.drainend)) as i32,
                        (self.y + self.h) as i32,
                    );
                }
                self.bm[2].on = true;
            }
            if reset {
                self.draining = 0;
                self.bm[2].on = false;
            }
        }
        if !fell && self.draining == 0 {
            self.bm[2].on = false;
        }
        self.owner = owner;
        self.health = health;
    }

    /// `Tick(dT)`.
    pub fn tick(&mut self, dt: f32) {
        match self.flash {
            1 => {
                self.bm[0].b.set_color(FLASH_CLR[0], FLASH_CLR[1], FLASH_CLR[2]);
                self.flash = 2;
            }
            2 => {
                let c = self.bm[0].b.rgb[0];
                let k = FLASH_SPEED * dt;
                let step = [
                    (FLASH_CLR[0] - HEALTH_CLR[0]) * k,
                    (FLASH_CLR[1] - HEALTH_CLR[1]) * k,
                    (FLASH_CLR[2] - HEALTH_CLR[2]) * k,
                ];
                let mut c = [c[0] - step[0], c[1] - step[1], c[2] - step[2]];
                if c[0] < HEALTH_CLR[0] {
                    c = HEALTH_CLR;
                    self.flash = 0;
                }
                self.bm[0].b.set_color(c[0], c[1], c[2]);
            }
            _ => {}
        }
        match self.draining {
            1 => {
                self.delay = DRAIN_DELAY;
                self.drainend = 0.0;
                self.drainx = self.x;
                self.drainw = self.bm[2].b.w as f32;
                self.drainx += self.w * self.health;
                self.bm[2].b.set_trans(LOST_TRANS);
                self.draining = 2;
            }
            2 => {
                if self.delay < 0.0 {
                    self.drainend += dt * (self.w * (1.0 / 1.85));
                    if self.drainend > self.drainw {
                        self.drainend = self.drainw;
                        self.draining = 0;
                    }
                    self.bm[2].set_pos(
                        self.drainx as i32,
                        self.y as i32,
                        (self.drainx + (self.drainw - self.drainend)) as i32,
                        (self.y + self.h) as i32,
                    );
                }
                if self.delay > 0.0 {
                    self.delay -= dt;
                }
            }
            _ => {}
        }
    }

    pub fn set_trans(&mut self, a: f32) {
        for b in &mut self.bm {
            b.b.set_trans(a);
        }
    }
}

/// One row's reads: the SEAL (an identity: a new one resets the bar), its m_health, and whether its
/// kit holds the satchel's ammunition.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub seal: usize,
    pub health: f32,
    pub satchel: bool,
}

/// CTeamNames' bars and dots.
#[derive(Clone, Debug)]
pub struct Team {
    pub bars: [HealthBar; 4],
    pub dots: [Plain; 4],
    pub rows: [bool; 4],
}

impl Team {
    /// Init's bars and dots (SetSize(65, 14), SetPos(450, RowY - 13); the dot Load(522, top + 2, 536,
    /// bottom)), the rows the units' SEALs (`rows[i]`: SetupTeamNameEntry found one: its dot off).
    pub fn init(rows: [bool; 4], has_satchel_tex: bool) -> Team {
        let mut bars = [HealthBar::new(), HealthBar::new(), HealthBar::new(), HealthBar::new()];
        let mut dots = [Plain::new(true), Plain::new(true), Plain::new(true), Plain::new(true)];
        for i in 0..4 {
            let top = row_y(i) - 13.0;
            let bottom = 14.0 + top;
            bars[i].w = 65.0;
            bars[i].h = bottom - top;
            bars[i].x = 450.0;
            bars[i].y = top;
            dots[i].b.load(522.0, 2.0 + top, 536.0, bottom, None);
            dots[i].texture = has_satchel_tex.then(|| SATCHEL_TEX.to_vec());
            if rows[i] {
                dots[i].on = false;
            }
        }
        Team { bars, dots, rows }
    }

    /// `SetOpacity(f)`'s bars and dots.
    pub fn set_opacity(&mut self, f: f32) {
        for i in 0..4 {
            self.bars[i].set_trans(f * BITMAP_TRANS);
            self.dots[i].b.set_trans(128.0 * f);
        }
    }

    /// `Tick(dT)`: each row's bar updated and ticked, its dot on with the satchel.
    pub fn tick(&mut self, rows: &[Option<Row>; 4], dt: f32) {
        for i in 0..4 {
            let Some(r) = rows[i] else { continue };
            self.bars[i].update(Some(r.seal), r.health);
            self.bars[i].tick(dt);
            self.dots[i].on = r.satchel;
        }
    }

    /// In Init's list order: per row, the bar's three bitmaps, then the dot.
    pub fn leaves(&self, out: &mut Vec<Leaf>) {
        for i in 0..4 {
            for b in &self.bars[i].bm {
                out.push(b.leaf());
            }
            out.push(self.dots[i].leaf());
        }
    }
}
