//! The HUD's 2D leaves drawn from the record (lane M6): CCoreState::Tick's three
//! `CHUD::DrawPhase`s and the draws after them, leaf by leaf as the port's `[hd]` lines give them
//! (`mission::HudLeaf`: the state each leaf's packet is built from -- what the tick decided). Each
//! leaf's packet is its class's own:
//!
//! - `C2DBitmap::MakePacket` ([`ui::bitmap::Bitmap`]): the texture's DMA reference (its select,
//!   which writes ALPHA_1 among its registers -- an untextured bitmap after it inherits that), a cnt
//!   of 7 and the sprite's two corners; through the caller's matrix for `Draw(m, mgr)`;
//! - `C2DString::MakePacket` ([`ui::string::make_packet`]: a batch relocator's `PreGetSprPacket`
//!   does nothing);
//! - `C2DPoly::MakePacket` ([`poly_packet`]): a triangle, its texture's reference, the frame
//!   buffer's alpha (an A+D ALPHA_1 of 0x54 before, 0x44 after) when asked for.
//!
//! A bitmap whose texture is missing (`m_hasTexture` and no texture behind its handle) draws
//! nothing; a leaf that is off draws nothing (its children are leaves of their own in the record).

use crate::mission::HudLeaf;
use pkt::spr::{Ptr, Q, Spr, Word};
use std::collections::HashMap;
use ui::font::{Font, FontTex};

/// What the HUD's draws keep between frames: fonts.rdr and the faces loaded, c2dstring.cpp's
/// `s_prim`, the scratchpad the packets are built in.
#[derive(Default)]
pub struct Hud {
    fonts: Option<gamez::rdr::Value>,
    /// (lane vujit2) shared, not cloned per frame (a face's glyph map cloned per call was ~2% of --play's main thread)
    faces: HashMap<String, Option<std::rc::Rc<Font>>>,
    pub st: ui::string::Statics,
    spr: Option<Spr>,
    /// (lane hud) `--play`'s computed HUD (`client::hud`) and the weapon list it reads; `Err` once
    /// it could not start (the reason).
    play: Option<Result<(client::hud::Hud, ui::equip::Weapons), String>>,
    /// (lane hud2) the string tables GetString reads (HudC) and the MESSAGE lines already queued.
    tables: ui::loc::Tables,
    messages_seen: usize,
    /// (lane hud3) the mission's database ("m51"): its string table (`<db>LOC.zar`, the mission package's)
    /// and mission.rdr's `ExtraStringTables`, as CLoadState::Init's func_002AF360 loads them.
    pub db: Option<String>,
    /// (lane hud6) theCompass's anchors the mission's open makes (the nav points and WhoIsTalking; the
    /// extraction regions'), once from the AI maps; the owner's cell word (GetLocation of the node's
    /// position a frame before: hd6's `[hd] C`) and that position; what was said once.
    anchors: Option<(
        Vec<(Vec<u8>, client::hudcompass::Anchor)>,
        Vec<(Vec<u8>, client::hudcompass::Anchor)>,
    )>,
    maploc: u32,
    prev_pos: Option<[f32; 3]>,
    said: std::collections::BTreeSet<&'static str>,
    /// (lane ai31) `data_00408F08`: the HUD owner's m_socom2_e1_4 as the last CHUD::Tick left it
    owner_up: bool,
    /// (lane pplayer13) the pause menu's title: mission.rdr's description (`client::hudpause::mission_name`)
    pause_title: Option<Vec<u8>>,
}

/// (lane ai31) The player dead: what CHUD::Tick's dead arm and the flashes read -- the killer's display name (its
/// vehicles.rdr entry's: `None` no such entity), the HUD's owner (GetHUDOwner: the SEAL the death camera follows --
/// the player, or the killer from its state 4) and whether it is up, CHUD::Flash's calls since the last frame.
pub struct Dead<'a> {
    pub name: Option<&'a [u8]>,
    pub owner_is_player: bool,
    pub owner_alive: bool,
    pub flashes: &'a [[f32; 4]],
}

/// (lane hud6) What the compass and the team panel read of the live frame: the player's node matrix (its
/// forward row 2 and position row 3), the AI maps, the teammates' SEALs found in the world (their node names
/// and positions, as the world holds them), the player's kit.
pub struct Live<'a> {
    pub node: [f32; 16],
    pub maps: Option<&'a sim::aimap::AiMaps>,
    pub mates: Vec<(Vec<u8>, [f32; 3])>,
    /// (lane hud6) the message pop-ups (lane pworld10's `client::popup`): the open one drawn
    pub popups: Option<&'a client::popup::Popups>,
    /// (lane pplayer12) the pause menu, open: its state, its drawn state and the options its lines show
    pub pause: Option<(&'a sim::pause::Pause, &'a client::hudpause::PauseDraw, sim::pause::Options)>,
}

/// The team panel's rows (CTeamNames::Init: team 2's unit -- the player, then able2 -- rows 0 and 1, team
/// 3's -- bravo1, bravo2 -- rows 2 and 3; the order inside a unit assumed the node names', said).
const ROW_SEALS: [&[u8]; 3] = [b"able2", b"bravo1", b"bravo2"];

/// The counts of one frame's HUD.
#[derive(Default, Debug)]
pub struct Drawn {
    pub leaves: usize,
    pub kicks: usize,
    pub refused: Vec<String>,
}

fn ftoi(f: f32) -> i32 {
    if f.is_nan() { 0 } else { f as i32 }
}

/// The C2D flag word's bits (`[hd]` prints the bitfield word after `m_uivar`).
const F_TRANS: u32 = 1 << 2;
const F_TEXTURE: u32 = 1 << 3;
const F_FRAME_ALPHA: u32 = 1 << 4;

/// `C2DPoly::MakePacket(cam)` (video mode 0: y through the pixel size), its texture's select
/// `qwc` quadwords long at `tex`.
pub fn poly_packet(
    spr: &mut Spr,
    scr: &ui::string::Screen,
    max_z: u32,
    prim: u32,
    frame_alpha: bool,
    tex: Option<(u32, u32)>,
    rgb: &[[f32; 4]; 3],
    uv: &[[f32; 4]; 3],
    v: &[[f32; 4]; 3],
) {
    let p0 = spr.get_packet(false);
    let mut p = p0;
    if let Some((t, n)) = tex {
        spr.set(
            p,
            [
                Word::V(n | 0x3000_0000),
                Word::P(Ptr::TexBlock { tex: t, off: 16 }),
                Word::V(0x1100_0000),
                Word::V(n | 0x5000_0000),
            ],
        );
        p += 1;
    }
    let tag = p;
    p += 1;
    let eop = if frame_alpha {
        // SCE_GIF_SET_TAG(1, 0, 0, 0, 0, 1), A+D: ALPHA_1 = 0x54
        spr.set(p, pkt::spr::q([0x0000_0001, 0x1000_0000, 0xE, 0]));
        spr.set(p + 1, pkt::spr::q([0x54, 0, 0x42, 0]));
        p += 2;
        0u64
    } else {
        1
    };
    let t = 3u64 | eop << 15 | 1 << 46 | (prim as u64 & 0x7FF) << 47 | 3u64 << 60;
    spr.set(p, pkt::spr::q([t as u32, (t >> 32) as u32, 0x512, 0]));
    p += 1;
    for i in 0..3 {
        spr.set(p, pkt::spr::qf(uv[i]));
        spr.set(p + 1, rgb[i].map(|x| Word::V(ftoi(x) as u32)));
        let x = ftoi(16.0 * (scr.topx + v[i][0] * scr.xpixel));
        let y = ftoi(16.0 * (scr.topy + v[i][1] * scr.ypixel));
        spr.set(
            p + 2,
            [Word::V(x as u32), Word::V(y as u32), Word::V(max_z), Word::V(ftoi(v[i][3]) as u32)],
        );
        p += 3;
    }
    if frame_alpha {
        // SCE_GIF_SET_TAG(1, 1, 0, 0, 0, 1), A+D: ALPHA_1 = 0x44
        spr.set(p, pkt::spr::q([0x0000_8001, 0x1000_0000, 0xE, 0]));
        spr.set(p + 1, pkt::spr::q([0x44, 0, 0x42, 0]));
        p += 2;
    }
    let qwc = (p - tag - 1) as u32;
    spr.set(tag, pkt::spr::q([0x1000_0000 | qwc, 0, 0, 0x5000_0000 | qwc]));
    spr.fifo_kick(p0, p - p0);
}

impl Hud {
    /// (lane combat4) the kit's reticle state as the HUD's spread last left it (CZKit::TickReticule / Recoil's
    /// `m_retoffsetx/y`, `m_retsize`) -- SetCurAccuracy's input; `None` before the play HUD starts.
    pub fn kit_ret(&self) -> Option<client::hudret::KitRet> {
        self.play.as_ref()?.as_ref().ok().map(|(h, _)| h.spread.ret([0.0, 0.0]))
    }

    /// (lane hud) `--play`'s HUD: CHUD::Tick's modelled parts on the player's own state (its stance
    /// machine's `m_desiredState` / `m_stancechanged` -- the HUD takes the flag -- and its kit), the
    /// frame's leaves for [`Hud::draw`]. `None` when the HUD could not start (said once).
    pub fn play_leaves(
        &mut self,
        body: &mut sim::machine::Body,
        ret: Option<client::hud::RetFrame<'_>>,
        dt: f32,
        files: &mut gamez::files::Files,
        assets: &gamez::world::Assets,
        messages: &[client::mzfree::Message],
        menu_up: bool,
        live: Option<&Live<'_>>,
        dead: Option<Dead<'_>>,
    ) -> Option<Vec<HudLeaf>> {
        let size = |n: &[u8]| {
            let id = assets.find_texture(n)?;
            let t = assets.libs[(id >> 16) as usize].texdata.get((id & 0xFFFF) as usize)?;
            Some((t.width as i32, t.height as i32))
        };
        // TranslateString: the modelled words are no table's names (hud_record holds the text)
        let translate = |s: &[u8]| s.to_vec();
        if self.play.is_none() {
            let start = (|| -> Result<_, String> {
                let font = self.face(files, assets, "font_text_01").ok_or("the face font_text_01")?;
                let wz = gamez::zar::Zar::open(&files.disc_file("run/zweapon.zar").ok_or("ZWEAPON.ZAR")?, 0, 1).ok_or("ZWEAPON.ZAR")?;
                let wl = ui::equip::Weapons::read(
                    &gamez::rdr::create(wz.fetch(wz.root.find(b"zweapon.rdr").ok_or("zweapon.rdr")?).ok_or("zweapon.rdr")?)
                        .ok_or("zweapon.rdr")?,
                );
                let mut hud = client::hud::Hud::init(&font, "font_text_01", &size, &translate);
                // (lane hud4) BitmapReticule::Init
                hud.init_reticle(&size);
                // (lane hud6) MapCompass and CTeamNames' bars: the rows whose SEAL the world has
                hud.init_compass(&size);
                let mut rows = [true, false, false, false];
                for (i, n) in ROW_SEALS.iter().enumerate() {
                    rows[i + 1] = live.is_some_and(|l| l.mates.iter().any(|(m, _)| m.eq_ignore_ascii_case(n)));
                }
                hud.init_team(rows, &size);
                // (lane hud2) the message queues over CMission::Init's rdrs
                let arch = ui::assets::RdrArchives::front_end(files);
                let rdrs = ["messages.rdr", "small_messages.rdr", "subtitles.rdr"].map(|n| arch.read(n));
                hud.init_queues(&font, [rdrs[0].as_ref(), rdrs[1].as_ref(), rdrs[2].as_ref()], &|n| {
                    assets.find_texture(n).is_some()
                });
                self.tables.load(files, "HudC", 0);
                // (lane hud3) the load screen's func_002AF360(the database): its table -- M51's
                // MESSAGE ids 10089 / 10041 are m51LOC.rdr's, in run/locale/states/m51loc.zar of the
                // mission's package -- then each of mission.rdr's ExtraStringTables (CMission::PreOpen)
                if let Some(db) = self.db.clone() {
                    self.tables.load(files, &db, 0);
                    let dir = if db.starts_with("mp") { "run/mp" } else { "run/sp" };
                    let extra = files
                        .open(&format!("{dir}/{db}/readerm.zar"))
                        .and_then(|f| gamez::zar::Zar::open(&f, 0, 1))
                        .and_then(|z| z.root.find(b"mission.rdr").and_then(|k| z.fetch(k)).and_then(gamez::rdr::create));
                    let names: Vec<String> = extra
                        .as_ref()
                        .and_then(|m| gamez::rdr::findtag(m, b"ExtraStringTables").and_then(|f| f.value()))
                        .map(|l| {
                            l.items()
                                .iter()
                                .filter_map(|i| i.string())
                                .map(|b| String::from_utf8_lossy(b).into_owned())
                                .collect()
                        })
                        .unwrap_or_default();
                    for n in names {
                        self.tables.load(files, &n, 0);
                    }
                    // (lane pplayer13) OpenPauseMenu's TranslateString(func_002A42A0(&theMission))
                    self.pause_title = extra.as_ref().map(|m| client::hudpause::mission_name(m, &self.tables));
                }
                Ok((hud, wl))
            })();
            if let Err(e) = &start {
                eprintln!("[hud] the play's HUD not started: {e}");
            }
            self.play = Some(start);
        }
        let Some(Ok((hud, wl))) = self.play.as_mut() else { return None };
        // (lane hud2) the MESSAGE commands' lines since the last frame, on theMission.m_messages
        if messages.len() > self.messages_seen
            && let Some(font) = self.faces.get("font_text_01").cloned().flatten()
        {
            for m in &messages[self.messages_seen..] {
                let text = match &m.text {
                    // GetString over the loaded tables (M51's objective ids 10089/10041: the mission's
                    // m51 table); an id none holds is refused
                    client::mzfree::MessageText::Id(id) => self
                        .tables
                        .tables
                        .iter()
                        .find_map(|t| t.find_id(*id as i32))
                        .and_then(|e| e.text.clone()),
                    client::mzfree::MessageText::Name(n) => Some(n.clone()),
                };
                match text {
                    Some(t) => hud.add_message(&t, m.centered, m.scale, &font, &translate),
                    None => eprintln!("[hud] refused: a MESSAGE's string {:?} (no loaded table has it)", m.text),
                }
            }
            self.messages_seen = messages.len();
        }
        // (the zoom class, the body's m_200: --play has no zoom control -- not zoomed)
        // (lane hud3) a mission camera's PlayCamera / the pause menu's OpenPauseMenu: CHUD::Off; their
        // end (CleanupCamera, TickOffState): CHUD::On -- in between CHUD::Tick's On() arm is skipped
        if menu_up != hud.menu_up {
            eprintln!(
                "[hud] CHUD::{} (a mission camera or the pause menu {})",
                if menu_up { "Off" } else { "On" },
                if menu_up { "up" } else { "done" }
            );
            if menu_up {
                hud.off();
            } else {
                hud.on(body.alive, &size);
            }
            hud.menu_up = menu_up;
        }
        let kit = client::hud::KitView::of(&body.kit, wl, false);
        let before = hud.refused;
        // (lane hud4) the reticle: the kit's TickReticule / Recoil per tick, then HudTick
        if let Some(r) = ret {
            let unclamped = hud.knock_unclamped;
            hud.tick_reticle(r, wl, &size);
            if hud.knock_unclamped && !unclamped {
                eprintln!("[hud] said: a shot's knock left unclamped (Recoil's clamp: no camera that tick, or a video mode not NTSC)");
            }
        }
        // (lane hud6) CTeamNames::Tick: each row's SEAL, m_health (1.0 as made: nothing in --play damages a
        // SEAL -- said), its kit's HasItemWithAmmo(152) (the player's kit; a teammate's kit is not modelled:
        // its dot refused, off)
        if let Some(l) = live {
            let mut rows = [None; 4];
            rows[0] = Some(client::hudteam::Row {
                seal: 0,
                health: 1.0,
                satchel: body.kit.has_item_with_ammo(152),
            });
            for (i, n) in ROW_SEALS.iter().enumerate() {
                if l.mates.iter().any(|(m, _)| m.eq_ignore_ascii_case(n)) {
                    rows[i + 1] = Some(client::hudteam::Row {
                        seal: i + 1,
                        health: 1.0,
                        satchel: false,
                    });
                }
            }
            if self.said.insert("team") {
                eprintln!(
                    "[hud] said: the team panel's health is each SEAL's m_health as made (1.0: no damage in --play); the teammates' satchel dots refused (their kits not modelled)"
                );
            }
            hud.tick_team(&rows, dt);
        }
        match dead {
            None => {
                hud.tick(
                    client::hud::Owner {
                        desired_state: body.desired_state,
                        stance_changed: &mut body.stance_changed,
                        kit,
                    },
                    dt,
                    &size,
                    &translate,
                );
                self.owner_up = true;
            }
            // (lane ai31) the player dead: the flashes CHUD::Flash added since the last frame, then CHUD::Tick's dead arm
            // (SetupSpectatingText's lines, Off, the letterbox; the owner-died arm when the owner's flag drops -- the
            // death, or the killer followed dying) -- client::huddeath, held by hud_death on cb-die-1
            Some(d) => {
                for f in d.flashes {
                    hud.flash(f[0], [0.0; 3], f[1], f[2], f[3]);
                }
                let arm = (self.owner_up && !d.owner_alive).then_some(d.owner_is_player);
                let killed_by = self.tables.string(0xec4f).to_vec();
                if self.said.insert("dead") {
                    eprintln!(
                        "[hud] the player dead: {:?} {:?}, the letterbox, the HUD off",
                        String::from_utf8_lossy(&killed_by),
                        d.name.map(|n| String::from_utf8_lossy(n).to_ascii_uppercase())
                    );
                }
                hud.dead_tick(!menu_up, &killed_by, d.name, arm, dt);
                self.owner_up = d.owner_alive;
            }
        }
        // (lane ai31) m_FlashFXVector's Tick (CCoreState::Tick's, after the HUD's phases)
        hud.tick_flashes(dt);
        // (lane hud6) the queues' Ticks (C2DMessage_Q::Tick, virtual in r0001; exact on hd6: hud_messages)
        if let Some(font) = self.faces.get("font_text_01").cloned().flatten() {
            hud.tick_queues(dt, &font);
        }
        // (lane hud6) MapCompass::Tick: the owner's node (forward row 2, position row 3), its cell (GetLocation
        // of the position a frame before, kept when off the maps), theCompass -- the mission's anchors, the
        // teammates' (ABLE / BRAVO at their SEALs' positions), the extraction's; the objectives' (TickObjectives)
        // and a sensed enemy's (HOSTILE ACQUIRED) refused
        if let Some(l) = live
            && let Some(maps) = l.maps
        {
            let (head, tail) = self.anchors.get_or_insert_with(|| {
                (
                    client::hudcompass::mission_anchors(maps),
                    client::hudcompass::extraction_anchors(maps),
                )
            });
            let pos = [l.node[12], l.node[13], l.node[14]];
            if let Some(loc) = maps.location(self.prev_pos.unwrap_or(pos)) {
                self.maploc = loc.word();
            }
            self.prev_pos = Some(pos);
            let mut mates: Vec<&(Vec<u8>, [f32; 3])> = l
                .mates
                .iter()
                .filter(|(n, _)| client::hudcompass::teammate_type(n).is_some())
                .collect();
            mates.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
            let mut anchors: Vec<Option<client::hudcompass::Anchor>> = head.iter().map(|(_, a)| Some(a.clone())).collect();
            for (n, p) in mates {
                let (ty, _) = client::hudcompass::teammate_type(n).unwrap();
                anchors.push(Some(client::hudcompass::Anchor {
                    enabled: true,
                    ty,
                    pos: *p,
                    maploc: None,
                    point: None,
                }));
            }
            anchors.extend(tail.iter().map(|(_, a)| Some(a.clone())));
            if self.said.insert("compass") {
                eprintln!(
                    "[hud] said: the compass's anchors -- {} nav points, {} teammates (their world nodes' positions), {} extraction; the objectives' (TickObjectives) and HOSTILE ACQUIRED refused",
                    head.len() - 1,
                    anchors.len() - head.len() - tail.len(),
                    tail.len()
                );
            }
            let i = client::hudcompass::Input {
                dt,
                fwd: [l.node[8], l.node[9], l.node[10]],
                pos,
                maploc: self.maploc,
                anchors: &anchors,
            };
            hud.tick_compass(&i);
        }
        if hud.refused != before
            && let Some(r) = hud.refused
        {
            eprintln!("[hud] refused: {r}");
        }
        let mut leaves = hud.leaves();
        // (lane pplayer12) the pause menu (CZPauseTest::Draw in the HUD's phase): the lines' texts OpenPauseMenu's --
        // GetString's for the plain lines and the options' -- the mission's name (func_002A42A0, asm only) refused
        if let Some((pz, d, o)) = live.as_ref().and_then(|l| l.pause)
            && d.drawn(pz.open)
            && let Some(font) = self.faces.get("font_text_01").cloned().flatten()
        {
            let g = |id: i32| Some(self.tables.string(id).to_vec());
            let lines: [Option<Vec<u8>>; 12] = [
                g(0xec60),
                g(0xec62),
                g(0xec61),
                g(if o.pitch_factor < 0.0 { 0xec67 } else { 0xec68 }),
                None,
                None,
                g(if o.help { 0xec65 } else { 0xec66 }),
                g(if o.auto_aim { 0xec63 } else { 0xec64 }),
                Some(if o.rumble {
                    b"VIBRATION: ON".to_vec()
                } else {
                    b"VIBRATION OFF".to_vec()
                }),
                // (FireModeSwapIsOn: the swap is refused by sim::pause, so the default's)
                Some(b"FIREMODE/TACMAP: DEFAULT".to_vec()),
                None,
                None,
            ];
            if self.pause_title.is_none() && self.said.insert("pause title") {
                eprintln!("[hud] refused: the pause menu's title (no mission.rdr read: no database)");
            }
            let n0 = leaves.len();
            d.leaves(
                &lines,
                self.pause_title.as_deref(),
                pz.panel,
                pz.question,
                &font,
                "font_text_01",
                &mut leaves,
            );
            if self.said.insert("pause leaves") {
                eprintln!(
                    "[hud] the pause menu drawn: {} leaves (bar {:?}, title {:?})",
                    leaves.len() - n0,
                    d.bar_y,
                    self.pause_title.as_ref().map(|t| String::from_utf8_lossy(t))
                );
            }
        }
        // (lane hud6) the open pop-up's items (CHudPopups::Draw), last
        if let Some(pp) = live.and_then(|l| l.popups)
            && let Some(m) = pp.shown()
            && let Some(font) = self.faces.get("font_text_01").cloned().flatten()
        {
            let text = client::popup::Popups::text(&self.tables, &m.text_id);
            // (lane loop2) the prompt translated (its Load's `true`)
            let prompt = ui::menu::translate(&self.tables, &pp.common.prompt.clone().unwrap_or_default());
            if !client::hudpopup::leaves(m, &pp.common, &text, &prompt, &font, "font_text_01", &mut leaves) && self.said.insert("popup") {
                eprintln!("[hud] said: a pop-up's word wider than its window (SkbWrapText's false): the lines before it drawn");
            }
        }
        Some(leaves)
    }

    fn face(&mut self, files: &mut gamez::files::Files, assets: &gamez::world::Assets, name: &str) -> Option<std::rc::Rc<Font>> {
        if self.fonts.is_none() {
            self.fonts = ui::assets::RdrArchives::front_end(files).read("fonts.rdr");
        }
        let fonts = self.fonts.as_ref()?;
        self.faces
            .entry(name.to_string())
            .or_insert_with(|| {
                let tex = |t: &[u8]| {
                    let id = assets.find_texture(t)?;
                    let (l, i) = ((id >> 16) as usize, (id & 0xFFFF) as usize);
                    Some(FontTex::from_texture(&assets.libs[l].textures[i], assets.libs[l].texdata.get(i)?))
                };
                Font::load(fonts, name.as_bytes(), &tex).map(std::rc::Rc::new)
            })
            .clone()
    }

    /// The frame's leaves, in order, into `feed` as VIF1 words (each kick's DMA chain walked: a
    /// texture reference read from the texture manager's selects).
    pub fn draw(
        &mut self,
        leaves: &[HudLeaf],
        files: &mut gamez::files::Files,
        assets: &gamez::world::Assets,
        tm: &texmgr::TexManager,
        feed: &mut dyn FnMut(Vec<u32>),
    ) -> Drawn {
        let scr = client::front::SCREEN;
        let mut d = Drawn::default();
        let mut spr = self.spr.take().unwrap_or_else(Spr::new);
        for leaf in leaves {
            let mut font: Option<std::rc::Rc<Font>> = None;
            match leaf {
                HudLeaf::Phase(_) | HudLeaf::Obj { .. } => continue,
                HudLeaf::Bitmap {
                    on,
                    flags,
                    x,
                    y,
                    w,
                    h,
                    prim,
                    rgb,
                    uv,
                    texture,
                    m,
                    ..
                } => {
                    if !on {
                        continue;
                    }
                    let t = texture.as_deref().and_then(|n| tm.handle(n.as_bytes()));
                    if flags & F_TEXTURE != 0 && t.is_none() {
                        if texture.is_some() {
                            d.refused.push(format!("a bitmap's texture {texture:?} not in the manager's table"));
                        }
                        continue;
                    }
                    let b = ui::bitmap::Bitmap {
                        tex: t,
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                        prim: *prim,
                        trans: flags & F_TRANS != 0,
                        rgb: *rgb,
                        uv: *uv,
                    };
                    let qwc = t
                        .and_then(|t| tm.tex[t].lib)
                        .map(|(l, i)| assets.libs[l].texdata[i].select_qwc as u32);
                    b.make_packet_m(&mut spr, &scr, ui::menu::MAX_Z, m.as_ref(), qwc);
                }
                HudLeaf::Poly {
                    on,
                    flags,
                    prim,
                    rgb,
                    uv,
                    vertex,
                    texture,
                } => {
                    if !on {
                        continue;
                    }
                    let t = match texture {
                        Some(n) => match tm.handle(n.as_bytes()) {
                            Some(t) => tm.tex[t].lib.map(|(l, i)| (t as u32, assets.libs[l].texdata[i].select_qwc as u32)),
                            None => {
                                d.refused.push(format!("a polygon's texture {n} not in the manager's table"));
                                continue;
                            }
                        },
                        None => None,
                    };
                    poly_packet(&mut spr, &scr, 0xFFFF, *prim, flags & F_FRAME_ALPHA != 0, t, rgb, uv, vertex);
                }
                HudLeaf::Str {
                    on,
                    flags,
                    num_chars,
                    depth,
                    font: face,
                    pos,
                    scale,
                    scale2,
                    off,
                    color,
                    centered,
                    right,
                    bright,
                    first_char,
                    spacing,
                    length,
                    num_lines,
                    short_length,
                    charwidth,
                    text,
                    ..
                } => {
                    if !on || *num_chars == 0 {
                        continue;
                    }
                    // a font of no name (`m_name` empty: never C2DFont::Load-ed -- the radio
                    // menu's, the nav points') has no texture, and a string with no texture
                    // draws nothing (the port's stream has none of them)
                    if face == "-" {
                        continue;
                    }
                    let Some(f) = self.face(files, assets, face) else {
                        d.refused.push(format!("the face {face}"));
                        continue;
                    };
                    let mut s = ui::string::Str {
                        text: text.clone(),
                        posx: pos[0],
                        posy: pos[1],
                        scale: *scale,
                        scale2: *scale2,
                        off: *off,
                        color: *color,
                        centered: *centered,
                        right: *right,
                        trans: flags & F_TRANS != 0,
                        bright: *bright,
                        first_char: *first_char as usize,
                        spacing: *spacing,
                        length: Some(*length),
                        num_lines: Some(*num_lines),
                        short_length: Some(*short_length),
                        charwidth: Some(*charwidth),
                    };
                    if let Err(e) = ui::string::make_packet(&mut s, &f, &scr, &mut self.st, &mut spr, *depth) {
                        d.refused.push(format!("a string: {e:?}"));
                    }
                    font = Some(f);
                }
                HudLeaf::Line { on, .. } => {
                    if *on {
                        d.refused.push("C2DLine: not written".into());
                    }
                    continue;
                }
            }
            d.leaves += 1;
            for k in spr.take() {
                let sel = |tex: u32| {
                    let t = match &font {
                        Some(f) => tm.handle(&f.texture(tex as i32)?.name)?,
                        None => tex as texmgr::TexId,
                    };
                    tm.select(assets, t)
                };
                match ui::draw::kick_words(&k, &sel) {
                    Ok(w) => {
                        d.kicks += 1;
                        feed(w)
                    }
                    Err(e) => d.refused.push(format!("a kick: {e}")),
                }
            }
        }
        self.spr = Some(spr);
        d
    }
}

#[allow(dead_code)]
fn _q(_: Q) {}
