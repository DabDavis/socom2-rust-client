//! The front end's frame drawn by this side (`CMenuState::Tick`, st_menu.cpp), the menu as
//! `ui::fe` runs it:
//!
//! ```text
//! thePipe.RenderUiNode(backplane)                  ui::draw (the relocator's loads at once)
//! m_buffer[0]->Load(true); ClearSaved()
//! FIFO_Load(TexPhase[0] buffer); camera Update; RenderWorld(ui)   Pipeline
//! DrawForeplane()                                   ui::draw
//! m_buffer[0]->Load(true); ClearSaved()
//! zSysFifoEnd(); zVid_Swap(true, true)
//! ```
//!
//! The texture state is CMenuState::Init's: `doSetupBuffers`, LoadWorld("ui") (the manager as
//! LoadWorld leaves it), ZuiInit, `ui/assetlib/uisk` referenced and hooked up (HookupLib), the font
//! library referenced, `g_relocDblBuf.Init()`; each screen's libraries as LoadFromDesign takes them
//! (GetLoadedLibRefs, autoload off, HookupLib each). Libraries are never released here
//! (`ReleaseLibRef` at a menu's unload: the engine keeps what it loaded).
//!
//! The ui world's camera: CMenuState::Init's `SetPosition(320, 0, 320)` on the camera node (its
//! rows the unit matrix).

use crate::pipeline::{FrameStats, Pipeline};
use crate::textures::TexMgr;
use gamez::files::Files;
use gamez::rdr::Value;
use gamez::world::{Engine, World};
use ui::assets::RdrArchives;
use ui::design::Design;
use ui::draw::{Draw2d, Out};
use ui::font::{Font, FontTex};
use ui::loc::Tables;
use ui::menu::{Menu, Paint};
use ui::string::Screen;
use ui::uivar::{Longevity, UiVars};

/// The screen `C2D::Init` sets for the front end (the oracle's op 27 answers the same: the 640x448
/// window at the GS's offset 1728, 1824, a pixel a unit).
pub const SCREEN: Screen = Screen {
    topx: 1728.0,
    topy: 1824.0,
    xpixel: 1.0,
    ypixel: 1.0,
    yoffset: [0.0; 2],
};

/// What the front end's run holds that the draws read besides the menu: the UI variables, the
/// teletypes' typing, the pop-up's looks (`ui::fe`'s; [`Live::of`]).
#[derive(Clone, Copy, Default)]
pub struct Live<'a> {
    pub vars: Option<&'a ui::equip::UiVars>,
    pub ttys: &'a [Option<(ui::tty::Tty, std::rc::Rc<Font>)>],
    pub popup: Option<&'a ui::popup::Look>,
}

impl<'a> Live<'a> {
    pub fn of(fe: &'a ui::fe::Frontend) -> Live<'a> {
        Live {
            vars: Some(&fe.s.uivars),
            ttys: &fe.s.ttys,
            popup: Some(&fe.s.popup.look),
        }
    }
}

/// The front end's drawing state.
pub struct Front {
    pub eng: Engine,
    pub files: Files,
    pub world: World,
    pub draw: Draw2d,
    pub fonts: Value,
    pub tables: Tables,
    /// The screens' designs whose libraries were taken (by name, in order).
    pub screens: Vec<Vec<u8>>,
    pub camera: [f32; 16],
    /// `theUIVarManager`.
    pub vars: std::cell::RefCell<UiVars>,
    /// Draw dlgMenu's VERSION text (on; off it is refused). It shows
    /// VERSION_STRING (main.cpp): the port drew none until its zui_2d.cpp CUIVariable view was
    /// fixed (decomp 0dd7c36b; its oracle op 31 reads the TEXT's string at the main menu) -- a
    /// recording made before that fix (rec3) differs there; off reproduces it.
    pub draw_uivars: bool,
    /// The world's children PrepModels added for the screen (`m_modelNodes`), by index.
    pub models: Vec<usize>,
    /// Fonts loaded (by face).
    font_cache: FontCache,
}

fn tm(pipe: &mut Pipeline) -> &mut texmgr::TexManager {
    pipe.textures.texmgr().expect("the front end's texture manager")
}

impl Front {
    /// CMenuState::Init's texture state over the disc, installed in `pipe` (the world buffer's
    /// load sent once, as the tick before the first frame leaves it).
    pub fn new(mut files: Files, pipe: &mut Pipeline, ovl: &overlay::Overlays) -> Result<Front, String> {
        let cstr = |a: u32| {
            let b = ovl.ftscore.at(a, 256)?;
            Some(b.split(|&c| c == 0).next()?.to_vec())
        };
        let vars = UiVars::engine(&cstr).ok_or("VERSION_STRING is not where main.cpp names it")?;
        let mut eng = Engine::new();
        let world = eng
            .load_world(&mut files, "ui")
            .ok_or("LoadWorld(\"ui\") refused")?
            .ok_or("no ui.zed")?;
        let mut tx = TexMgr::new(&eng.assets, None).map_err(|e| format!("the texture manager: {e:?}"))?;
        // ZuiInit; uisk referenced and hooked up; the font library referenced
        for (name, hook) in [(&b"ui/assetlib/uisk"[..], true), (b"common/assetlib/font", false)] {
            let l = eng
                .lib_ref(&mut files, name)
                .ok_or_else(|| format!("the library {}", String::from_utf8_lossy(name)))?;
            if l == tx.m.lib_count() {
                tx.m.add_lib(&eng.assets, l).map_err(|e| format!("{e:?}"))?;
            }
            if hook {
                tx.m.hookup_lib(l).map_err(|e| format!("{e:?}"))?;
            }
        }
        let draw = Draw2d::new(&mut tx.m);
        // thePipe.m_714 (m_doUI) = 1
        pipe.do_ui = true;
        pipe.landmark_far = Some(landmark_far_plane(&world)?);
        pipe.set_textures(Box::new(tx), &eng.assets);
        let arch = RdrArchives::front_end(&mut files);
        let fonts = arch.read("fonts.rdr").ok_or("fonts.rdr")?;
        let mut tables = Tables::default();
        // CMission::Init's HudC (at start-up, for good), then CMenuState::Init's UIMn
        tables.load(&mut files, "HudC", 0);
        tables.load(&mut files, "UIMn", 0);
        let mut camera = pkt::vu0::IDENTITY;
        camera[12] = 320.0;
        camera[14] = 320.0;
        Ok(Front {
            eng,
            files,
            world,
            draw,
            fonts,
            tables,
            screens: vec![],
            camera,
            vars: std::cell::RefCell::new(vars),
            draw_uivars: true,
            models: vec![],
            font_cache: Default::default(),
        })
    }

    /// LoadFromDesign's libraries: referenced, autoload off, hooked up (HookupLib) -- a library new
    /// to the engine added to the manager first.
    pub fn screen(&mut self, name: &[u8], d: &Design, pipe: &mut Pipeline) -> Result<(), String> {
        self.screens.push(name.to_vec());
        self.font_cache.borrow_mut().clear();
        let mut libs = d.libraries.clone();
        if d.font_lib {
            libs.push(b"common/assetlib/font".to_vec());
        }
        for (k, name) in libs.iter().enumerate() {
            let Some(l) = self.eng.lib_ref(&mut self.files, name) else {
                continue;
            };
            let m = tm(pipe);
            if l == m.lib_count() {
                m.add_lib(&self.eng.assets, l).map_err(|e| format!("{e:?}"))?;
            }
            if k < d.libraries.len() {
                self.eng.assets.libs[l].autoload = false;
                tm(pipe).hookup_lib(l).map_err(|e| format!("{e:?}"))?;
            }
        }
        self.prep_models(d)?;
        Ok(())
    }

    /// `CGameMenu::PrepModels`: each design model made an instance (`CreateInstance(name, &pos)`:
    /// at (320 + azimuth, elev, 320 - distance)), dynamically lit through its tree, named, added to
    /// the world (its grid cells), its descendants' visual flags set, turned by `SetRotation` of
    /// the design's angles. The last screen's are taken out of the world first (the menu's
    /// unload deletes them).
    pub fn prep_models(&mut self, d: &Design) -> Result<(), String> {
        for &c in self.models.iter().rev() {
            self.world.cells.remove(c);
            self.world.tree.children.remove(c);
        }
        self.models.clear();
        for m in &d.models {
            if m.use_model_uivar {
                return Err("a model named by a UI variable".into());
            }
            let Some(at) = self.eng.assets.find_model(&m.model) else { continue };
            let Some(mut node) = self.eng.assets.instance_of(at) else {
                continue;
            };
            let mut mx = node.matrix();
            mx[12] = 320.0 + m.azimuth;
            mx[13] = m.elev;
            mx[14] = 320.0 - m.distance;
            node.walk_mut(&mut |n| n.set_flags(n.flags() | gamez::node::F_DYNAMIC_LIGHT));
            node.name = m.name.clone();
            descendant_visuals(&mut node);
            ui::menu::set_rotate(&mut mx, [m.rot_x; 3]);
            node.set_matrix(&mx);
            let i = self.world.tree.children.len();
            self.world.cells.insert(i, &node.matrix(), &node.bbox());
            self.world.tree.children.push(node);
            self.models.push(i);
        }
        Ok(())
    }

    /// The models' nodes as the scripts left them (`ui::fe`'s menu nodes for each instance's tree,
    /// in the tree's order): each matrix and active flag copied into the world's instance.
    pub fn sync_models(&mut self, menu: &Menu, model_nodes: &[(usize, gamez::node::Node)]) {
        let mut src = model_nodes.iter();
        for &c in &self.models {
            let mut moved = false;
            self.world.tree.children[c].walk_mut(&mut |n| {
                if let Some((k, _)) = src.next() {
                    let m = menu.nodes[*k].matrix;
                    if m != n.matrix() {
                        n.set_matrix(&m);
                        moved = true;
                    }
                    let f = n.flags();
                    let on = menu.nodes[*k].active;
                    n.set_flags(if on {
                        f | gamez::node::F_ACTIVE
                    } else {
                        f & !gamez::node::F_ACTIVE
                    });
                }
            });
            if moved {
                // SetPosition's UpdateGrid: the node's cells again
                let n = &self.world.tree.children[c];
                let (m, b) = (n.matrix(), n.bbox());
                self.world.cells.remove(c);
                self.world.cells.insert(c, &m, &b);
            }
        }
    }

    /// One root's walk (`RenderUiNode`) then `m_buffer[0]->Load(true)` and `ClearSaved`: what
    /// reaches the GS, in order.
    pub fn walk(&mut self, menu: &Menu, root: usize, d: &Design, live: &Live, ticked: bool, pipe: &mut Pipeline) -> Vec<Out> {
        let mut out = vec![];
        let assets = &self.eng.assets;
        let tmr: &mut texmgr::TexManager = pipe.textures.texmgr().expect("texmgr");
        let has = |n: &[u8]| tmr_has(assets, n);
        let (fonts, cache) = (&self.fonts, &self.font_cache);
        let font = |f: &[u8]| font_of(fonts, assets, cache, f);
        let vars = &self.vars;
        let draw_uivars = self.draw_uivars;
        let uivar = |v: &ui::design::UiVarSpec| {
            if !draw_uivars && v.name.eq_ignore_ascii_case(b"VERSION_STRING") {
                return None;
            }
            // theUIVarManager: the front end's variables (ui::fe's: mission.rdr's UiVars, the
            // equipment's, DBNAME ...) first, then the engine's (VERSION_STRING). The spec's
            // `Add(name, value, UIVL_TEMPORARY)`: a value replaces a temporary variable's
            if let Some(fv) = live.vars
                && let Some((_, val, lg)) = fv.vars.iter().find(|x| x.0.eq_ignore_ascii_case(&v.name))
            {
                if let Some(sv) = &v.value
                    && *lg == ui::equip::UIVL_TEMPORARY
                {
                    return ui::uivar::format(Some(sv));
                }
                return match val {
                    ui::equip::UiValue::None => Some(vec![]),
                    ui::equip::UiValue::Int(i) => Some(i.to_string().into_bytes()),
                    // %f: the host's printf
                    ui::equip::UiValue::Real(_) => None,
                    ui::equip::UiValue::Str(s) => Some(s.clone()),
                    // (lane ai31) a list's Format (SPCareerStats): not written
                    ui::equip::UiValue::List(_) => None,
                };
            }
            let mut m = vars.borrow_mut();
            let i = m.add(&v.name, v.value.as_ref(), Longevity::Temporary);
            ui::uivar::format(m.vars[i].value.as_ref())
        };
        let paint = Paint {
            scr: SCREEN,
            tables: &self.tables,
            font: &font,
            menu_font: d.font.clone(),
            has_texture: &has,
            uivar: &uivar,
            ttys: live.ttys,
            popup: live.popup,
            ticked,
        };
        self.draw.render_ui_node(menu, root, &paint, tmr, assets, &mut out);
        // m_buffer[0]->Load(true): nothing when its list is empty
        if !tmr.buffers[0].texs.is_empty() || !tmr.buffers[0].pals.is_empty() {
            match tmr.hookup(0, None).ok().and_then(|_| tmr.load(0).cloned()) {
                Some(c) => {
                    let _ = tmr.update_selects(0);
                    if let Some(g) = tmr.gif(&c, assets) {
                        out.push(Out::Path3(g));
                    }
                }
                None => self.draw.faults.refused.push("buffer 0's Load(true)".into()),
            }
        }
        self.draw.reloc.last = [None; 3];
        out
    }

    /// The frame as the GS gets it: the last frame's `zVid_Swap(true, true)` (its display
    /// registers and the restore: this frame's buffer set up and cleared), then `CMenuState::Tick`'s
    /// drawing after the menu's tick -- the backplane, the ui world, the foreplane. `ticked`: the
    /// menu's looks are the executor's.
    pub fn frame(&mut self, menu: &Menu, d: &Design, live: &Live, ticked: bool, pipe: &mut Pipeline) -> FrameStats {
        pipe.swap(true, true);
        self.draw.faults = Default::default();
        let back = self.walk(menu, menu.back, d, live, ticked, pipe);
        feed(pipe, back);
        pipe.fifo_load_phase0(&self.eng.assets);
        let st = pipe.render_world(&self.world, &self.eng.assets, &self.camera, 0.0, 0);
        let fore = self.walk(menu, menu.fore, d, live, ticked, pipe);
        feed(pipe, fore);
        st
    }
}

/// `CCamera::GetLandmarkFarPlane(world)` for the world's camera as loaded: twice the largest
/// landmark's radius (`GetRadiusSq`: the further bbox corner from the origin), at least the grid's
/// diagonal across x/z, four times the camera's far plane when that is further.
pub fn landmark_far_plane(world: &World) -> Result<f32, String> {
    let mut max_r = 0f32;
    for l in &world.landmarks {
        let b = l.bbox();
        let a = (b[0] * b[0] + b[1] * b[1]) + b[2] * b[2];
        let c = (b[3] * b[3] + b[4] * b[4]) + b[5] * b[5];
        let r = a.max(c);
        if r > max_r {
            max_r = r;
        }
    }
    let mut f = 2.0 * max_r.sqrt();
    let g = &world.cells;
    let xx = 0.0 - g.dim * g.cx as f32;
    let zz = 0.0 - g.dim * g.cy as f32;
    let diag = (xx * xx + zz * zz).sqrt();
    if diag > f {
        f = diag;
    }
    let mut cam = pkt::camera::Camera::new();
    match &world.camera {
        Some(Ok(p)) => cam.load(p),
        _ => return Err("the ui world has no camera".into()),
    }
    let far = cam.p[pkt::camera::p::FAR];
    if far > f {
        f = 4.0 * far;
    }
    Ok(f)
}

/// `CNode::SetDescendantVisuals(true)`: a node has visuals when it or a descendant has one.
fn descendant_visuals(n: &mut gamez::node::Node) -> bool {
    let mut any = false;
    for c in &mut n.children {
        any |= descendant_visuals(c);
    }
    let has = !n.visuals.is_empty() || any;
    let f = n.flags();
    n.set_flags(if has {
        f | gamez::node::F_HAS_VISUALS
    } else {
        f & !gamez::node::F_HAS_VISUALS
    });
    has
}

type FontCache = std::cell::RefCell<std::collections::HashMap<Vec<u8>, Option<Font>>>;

/// A face out of fonts.rdr (`C2DFont::Load`), kept until the next screen: its textures by
/// `GetTexHandle` over the loaded libraries (the engine's list in order -- font_titlebar_01's lives
/// in the ui libraries, not the font library).
fn font_of(fonts: &Value, assets: &gamez::world::Assets, cache: &FontCache, face: &[u8]) -> Option<Font> {
    let tex = |t: &[u8]| {
        let id = assets.find_texture(t)?;
        let (l, i) = ((id >> 16) as usize, (id & 0xFFFF) as usize);
        Some(FontTex::from_texture(&assets.libs[l].textures[i], assets.libs[l].texdata.get(i)?))
    };
    cache
        .borrow_mut()
        .entry(face.to_vec())
        .or_insert_with(|| Font::load(fonts, face, &tex))
        .clone()
}

/// `PrepTexture`'s test: a loaded library holds the texture.
fn tmr_has(assets: &gamez::world::Assets, n: &[u8]) -> bool {
    assets.find_texture(n).is_some()
}

/// What a walk sends, into the pipeline in order.
pub fn feed(pipe: &mut Pipeline, outs: Vec<Out>) {
    for o in outs {
        match o {
            Out::Vif(w) => {
                pipe.feed_vif(&w);
            }
            Out::Path3(q) => pipe.feed_path3(q),
        }
    }
}
