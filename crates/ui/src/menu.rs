//! The menu's node tree and its draw walk (`zui/zui.cpp` CGameMenu, `zrender/zrndr_pipe.cpp`
//! CPipe::RenderUiNode / RenderUiNodeRecursive, `ztwod/zui_2d.cpp` C2DVisual::Render and the
//! controls' Draw).
//!
//! **The tree.** The constructor makes the top node with two children, the backplane and the
//! foreplane (`SetPosition(0, 0, zVid.maxZ - 1)`: 65534). `LoadFromDesign` hangs a node off them per
//! 2D object (`AddNode` / `Add2dNode`): the background image (type IMAGE with a texture found) under
//! the backplane, the fader (MENUFADER: black, 640 x 448, untextured) under the foreplane, each
//! control then its children, then each object -- under the node its CHILDOF names (`FindChild(name,
//! true)` from the top: the children first, then each child's subtree, names compared exactly), else
//! under the backplane, at its XPOS/YPOS with its OPACITY and its name. The fader is moved to the
//! foreplane's end (DeleteChild + AddChild), then the pop-up (POPUP, inactive) added after it.
//!
//! **The walk.** CMenuState::Tick draws `RenderUiNode(backplane)`, then the world, then
//! `DrawForeplane` (`RenderUiNode(foreplane)`): the unit matrix pushed, then per active node its
//! matrix multiplied on (the node's under its parent's), its opacity pushed when below 0.9921875
//! (multiplied into the one under it), its visuals drawn (`m_simpletrans` set: never deferred to the
//! alpha list), then each child. A 2D visual (`C2DVisual::Render`) sets the object's transparency to
//! the stack's opacity x 128 first when it is below 1, then calls the object's `Draw(m, reloc)`.
//!
//! Not modelled here (said where they would be read): the VU lights packet RenderVisual kicks before
//! a node's first visual (`NodeSetup`, 0x3B6B20 -- VIF1 to VU1, not PATH2), the soft keyboards
//! (`PrepSkbsForDisplay`), a UI variable's value (a runtime state), the controls' children drawn
//! again through `C2D::Draw(cam)`, and what the menu's scripts do to the nodes once ticked.

use crate::bitmap::Bitmap;
use crate::design::{Design, Obj, Spec};
use crate::font::Font;
use crate::loc::Tables;
use crate::string::{Screen, Str};
use pkt::vu0::{self, M44};

/// `zVid.maxZ` (zvid_init.cpp: `iMaxZ` 0xFFFF).
pub const MAX_Z: f32 = 65535.0;

/// A `zdb::CNode` as the menu uses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: Vec<u8>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// `m_matrix` (the unit matrix, `SetPosition` writing row 3).
    pub matrix: M44,
    /// `m_Opacity`.
    pub opacity: f32,
    /// `m_active`.
    pub active: bool,
    /// The 2D object its one visual draws (`C2DVisual`), an index into [`Menu::objs`].
    pub visual: Option<usize>,
}

impl Node {
    /// A node of that name (identity matrix, opaque, active, no visual).
    pub fn new_named(name: &[u8]) -> Node {
        Node::new(name)
    }

    fn new(name: &[u8]) -> Node {
        Node {
            name: name.to_vec(),
            parent: None,
            children: vec![],
            matrix: vu0::IDENTITY,
            opacity: 1.0,
            active: true,
            visual: None,
        }
    }
}

/// What kind of 2D object a node's visual draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The design's background image (`m_bmpd0`: 0, 0, 640, 448).
    Background { texture: Vec<u8> },
    /// The fader (`m_fader`): untextured, black, opaque.
    Fader,
    /// A TEXT object (`CRenderableString`).
    Text,
    /// An IMAGE object (`CPlainBmp`).
    Image,
    /// A BUTTON (`C2DButton`, a C3StateButton): its background and caption in the state shown.
    Button,
    /// The pop-up (`CPopUpDialog`).
    Popup,
    /// Another type: its control is made, its drawing is not modelled.
    Other(&'static str),
}

/// A 2D object the menu made.
#[derive(Clone, Debug, PartialEq)]
pub struct Obj2d {
    pub kind: Kind,
    /// The design object it was made from (`None`: the background, the fader, the pop-up).
    pub obj: Option<Obj>,
    /// The node its `Slot10` was told of.
    pub node: usize,
    /// A button's state shown (`m_state`), an index into its spec's states: [`PRESSED`],
    /// [`ACTIVE`] (the focus: the button's `m_pressed`), [`NORMAL`], [`DISABLED`].
    pub state: usize,
    /// A button's ticked looks: its caption's `C2DString` pulse (`m_elapsedTime`, the alpha its
    /// Tick set; 100 from SetCaptionStyle), its background's `CPlainBmp` pulse (`m_curtrans`,
    /// `SetPulse`'s period, the alpha), and `m_pressTime`.
    pub looks: Looks,
}

/// See [`Obj2d::looks`].
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Looks {
    pub cap_elapsed: f32,
    pub cap_trans: f32,
    pub bg_cur: f32,
    pub bg_period: f32,
    pub bg_trans: f32,
    pub press: f32,
}

/// The spec's states, as `Spec::Button::states` lists them.
pub const PRESSED: usize = 0;
pub const ACTIVE: usize = 1;
pub const NORMAL: usize = 2;
pub const DISABLED: usize = 3;

/// A `CGameMenu`'s nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub nodes: Vec<Node>,
    pub objs: Vec<Obj2d>,
    /// `m_nodeTop` (index 0), `m_pBackplaneNode`, `m_pForeplaneNode`, the fader's node
    /// (`data_0049EA98`), `m_popupnode`.
    pub top: usize,
    pub back: usize,
    pub fore: usize,
    pub fader: Option<usize>,
    pub popup: Option<usize>,
    /// `m_buttons`: the controls' objects in order.
    pub buttons: Vec<usize>,
    /// `m_activeButton`: an index into `buttons`.
    pub active_button: usize,
    /// Each object's `CanHandleInput` (C2D's constructor sets it; a TEXT's LoadSpec clears it).
    pub can_input: Vec<bool>,
    /// The buttons `SetActive` made active, in order: their ONACTIVATE actions (event 2) are the
    /// caller's to run (`exec`), which drains this.
    pub activated: Vec<usize>,
}

impl Default for Menu {
    fn default() -> Self {
        Menu::new()
    }
}

/// One 2D object drawn by the walk: the object, the stack's top it was drawn through, and the
/// transparency `C2DVisual::Render` set on it first (`None`: the stack's opacity was 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub obj: usize,
    pub m: M44,
    pub trans: Option<f32>,
}

impl Menu {
    /// The constructor: the top node, the backplane and the foreplane under it, the foreplane at
    /// `maxZ - 1`.
    pub fn new() -> Menu {
        let mut m = Menu {
            nodes: vec![Node::new(b"")],
            objs: vec![],
            top: 0,
            back: 0,
            fore: 0,
            fader: None,
            popup: None,
            buttons: vec![],
            active_button: 0,
            can_input: vec![],
            activated: vec![],
        };
        m.back = m.create(b"CGameMenu backplane");
        m.fore = m.create(b"CGameMenu foreplane");
        m.add_child(0, m.back);
        m.add_child(0, m.fore);
        m.set_position(m.fore, 0.0, 0.0, MAX_Z - 1.0);
        m
    }

    fn create(&mut self, name: &[u8]) -> usize {
        self.nodes.push(Node::new(name));
        self.nodes.len() - 1
    }

    /// `CNode::AddChild` (a node already the parent's child is not added again).
    pub fn add_child(&mut self, parent: usize, child: usize) {
        if self.nodes[child].parent == Some(parent) {
            return;
        }
        if let Some(p) = self.nodes[child].parent {
            self.delete_child(p, child);
        }
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    /// `CNode::DeleteChild`: out of the list, the order of the rest kept.
    pub fn delete_child(&mut self, parent: usize, child: usize) {
        let c = &mut self.nodes[parent].children;
        if let Some(i) = c.iter().position(|&n| n == child) {
            c.remove(i);
            self.nodes[child].parent = None;
        }
    }

    /// `CNode::SetPosition`: row 3.
    pub fn set_position(&mut self, n: usize, x: f32, y: f32, z: f32) {
        self.nodes[n].matrix[12] = x;
        self.nodes[n].matrix[13] = y;
        self.nodes[n].matrix[14] = z;
    }

    /// `CNode::FindChild(name, deep)`: among the children (the name compared exactly), then, when
    /// deep, below each child in turn.
    pub fn find_child(&self, from: usize, name: &[u8], deep: bool) -> Option<usize> {
        let c = &self.nodes[from].children;
        if let Some(&n) = c.iter().find(|&&n| self.nodes[n].name == name) {
            return Some(n);
        }
        if deep {
            return c.iter().find_map(|&n| self.find_child(n, name, true));
        }
        None
    }

    /// `AddNode(obj, mgr, parent)`: a node with the object's visual, under the parent.
    fn add_node(&mut self, kind: Kind, obj: Option<Obj>, parent: usize) -> usize {
        let node = self.create(b"Add2dNode");
        // a TEXT's LoadSpec clears it, and CPlainBmp's constructor (an IMAGE, the fader, the
        // background)
        // (and the classes built on either: CTeleType, CWrappedText, CSecureText, CHProgressBar)
        let text = match &kind {
            Kind::Text | Kind::Image | Kind::Fader | Kind::Background { .. } => true,
            Kind::Other(t) => t.contains("TEXT") || t.contains("TELETYPE") || t.contains("PROGRESS"),
            _ => false,
        };
        self.objs.push(Obj2d {
            kind,
            obj,
            node,
            state: NORMAL,
            looks: Looks {
                cap_trans: 100.0,
                bg_trans: 128.0,
                ..Looks::default()
            },
        });
        self.can_input.push(!text);
        self.nodes[node].visual = Some(self.objs.len() - 1);
        self.add_child(parent, node);
        node
    }

    /// `Add2dNode(obj)`: under the node CHILDOF names (searched deep from the top), else the
    /// backplane; placed, its opacity and name set. The object's index.
    fn add_2d_node(&mut self, o: &Obj) -> usize {
        let found = if o.child_of.is_empty() {
            None
        } else {
            self.find_child(self.top, &o.child_of, true)
        };
        let parent = found.unwrap_or(self.back);
        let kind = match &o.spec {
            Spec::Text { .. } => Kind::Text,
            Spec::Image { .. } => Kind::Image,
            Spec::Button { handler: false, .. } => Kind::Button,
            Spec::Button { handler: true, .. } => Kind::Other("HANDLERBUTTON"),
            Spec::Other(t) => Kind::Other(t),
        };
        let mut plain = o.clone();
        plain.children.clear();
        let node = self.add_node(kind, Some(plain), parent);
        self.set_position(node, o.x as f32, o.y as f32, 0.0);
        self.nodes[node].opacity = o.opacity;
        self.nodes[node].name = o.name.clone();
        self.objs.len() - 1
    }

    /// `LoadFromDesign`'s nodes, in its order. `has_texture` answers whether a texture handle with
    /// a texture is found (`PrepTexture`), for the background.
    pub fn load_from_design(d: &Design, has_texture: &dyn Fn(&[u8]) -> bool) -> Menu {
        let mut m = Menu::new();
        if d.background_type == 0 && has_texture(&d.background) {
            m.add_node(
                Kind::Background {
                    texture: d.background.clone(),
                },
                None,
                m.back,
            );
        }
        let fader = m.add_node(Kind::Fader, None, m.fore);
        m.nodes[fader].name = b"MENUFADER".to_vec();
        m.fader = Some(fader);
        for c in &d.controls {
            let k = m.add_2d_node(c);
            m.buttons.push(k);
            for ch in &c.children {
                m.add_2d_node(ch);
            }
        }
        for o in &d.objects {
            m.add_2d_node(o);
        }
        m.delete_child(m.fore, fader);
        m.add_child(m.fore, fader);
        let popup = m.add_node(Kind::Popup, None, m.fore);
        m.nodes[popup].name = b"POPUP".to_vec();
        m.nodes[popup].active = false;
        m.popup = Some(popup);
        // (the script libraries loaded and started, ONSTART's actions run: the menu's scripts)
        if !m.buttons.is_empty() {
            m.active_button = 0;
            let b = m.buttons[0];
            if !m.can_input[b] {
                m.make_next_button_active();
            } else {
                m.set_active(b);
            }
        }
        m
    }

    /// `C2DButton::SetActive` (another kind's is C2D's, nothing): the focus state shown. (Its
    /// actions on event 2 -- scripts -- are the caller's to run.)
    pub fn set_active(&mut self, o: usize) {
        if self.objs[o].kind == Kind::Button && self.can_input[o] {
            self.show(o, ACTIVE);
            self.activated.push(o);
        }
    }

    /// A state shown: `m_state` and its looks (SetCaptionStyle: the caption at alpha 100;
    /// `m_background.SetPulse(period)`: 0 stops it at 128).
    fn show(&mut self, o: usize, state: usize) {
        self.objs[o].state = state;
        let period = match self.objs[o].obj.as_ref().map(|x| &x.spec) {
            Some(Spec::Button { states, .. }) => states[state].pulse,
            _ => 0.0,
        };
        let l = &mut self.objs[o].looks;
        l.cap_trans = 100.0;
        if period == 0.0 {
            l.bg_trans = 128.0;
        }
        l.bg_period = period;
    }

    /// `C2DButton::Tick(dT)`: the caption's pulse, the background's, the pressed look's end.
    pub fn tick_button(&mut self, o: usize, dt: f32) {
        if self.objs[o].kind != Kind::Button {
            return;
        }
        let st = match self.objs[o].obj.as_ref().map(|x| &x.spec) {
            Some(Spec::Button { states, .. }) => states[self.objs[o].state].clone(),
            _ => return,
        };
        let l = &mut self.objs[o].looks;
        if st.glowy {
            // C2DString::Tick, STRING_PULSE
            l.cap_elapsed += dt / 2.0;
            if !(l.cap_elapsed <= st.glow_time) {
                l.cap_elapsed -= st.glow_time;
            }
            let s = (3.14f32 * (l.cap_elapsed / st.glow_time)).sin();
            l.cap_trans = 128.0 * (st.glow[0] + s * (st.glow[1] - st.glow[0]));
        }
        if l.bg_period != 0.0 {
            // CPlainBmp::Tick
            l.bg_cur += 6.283_185_5 * (dt / l.bg_period);
            if !(l.bg_cur <= 6.283_185_5) {
                l.bg_cur -= 6.283_185_5;
            }
            if l.bg_cur < 0.0 {
                l.bg_cur += 6.283_185_5;
            }
            l.bg_trans = 64.0 + 64.0 * l.bg_cur.sin();
        }
        if l.press > 0.0 {
            if l.press > dt {
                l.press -= dt;
            } else {
                l.press = 0.0;
                let s = if self.can_input[o] { ACTIVE } else { DISABLED };
                self.show(o, s);
            }
        }
    }

    /// `SetCanHandleInput(val)`: a button's on shows NORMAL unless pressed or active, off DISABLED.
    pub fn set_can_input(&mut self, o: usize, val: bool) {
        self.can_input[o] = val;
        if self.objs[o].kind == Kind::Button {
            if val {
                if self.objs[o].state != PRESSED && self.objs[o].state != ACTIVE {
                    self.show(o, NORMAL);
                }
            } else {
                self.show(o, DISABLED);
            }
        }
    }

    /// `C2DButton::SetNormal`.
    pub fn set_normal(&mut self, o: usize) {
        if self.objs[o].kind == Kind::Button && self.can_input[o] {
            self.show(o, NORMAL);
        }
    }

    /// `C2DButton::Slot27` (pressed: the PRESSED state for 0.2 s, which Tick then ends).
    pub fn set_pressed(&mut self, o: usize) {
        if self.objs[o].kind == Kind::Button && self.can_input[o] {
            self.show(o, PRESSED);
            self.objs[o].looks.press = 0.2;
        }
    }

    /// `MakeNextButtonActive`: the active one made normal, the next that takes input made active
    /// (none taking input: the walk goes round once more and stops where it is). Whether it moved.
    pub fn make_next_button_active(&mut self) -> bool {
        self.step_button(1)
    }

    /// `MakePrevButtonActive`.
    pub fn make_prev_button_active(&mut self) -> bool {
        self.step_button(-1)
    }

    fn step_button(&mut self, dir: i32) -> bool {
        let n = self.buttons.len();
        if n == 0 {
            return false;
        }
        let old = self.active_button;
        self.set_normal(self.buttons[old]);
        self.active_button = (old as i32 + dir).rem_euclid(n as i32) as usize;
        let b = self.buttons[self.active_button];
        if !self.can_input[b] {
            if self.buttons.iter().any(|&b| self.can_input[b]) {
                self.step_button(dir);
            }
        } else if self.active_button != old {
            self.set_active(b);
        }
        self.active_button != old
    }

    /// `MakeButtonActive(name)`: the active one made normal, the node of that name's object made
    /// active and, when it is one of the buttons, the active index.
    pub fn make_button_active(&mut self, name: &[u8]) {
        if self.buttons.is_empty() {
            return;
        }
        self.set_normal(self.buttons[self.active_button]);
        let Some(node) = self.find_child(self.top, name, true) else {
            return;
        };
        let Some(o) = self.nodes[node].visual else { return };
        self.set_active(o);
        if let Some(i) = self.buttons.iter().position(|&b| b == o) {
            self.active_button = i;
        }
    }

    /// `CPipe::RenderUiNode(node)`: the 2D objects drawn, in order.
    pub fn walk(&self, root: usize) -> Vec<Draw> {
        let mut out = vec![];
        let mut opacity = vec![1.0f32];
        self.walk_node(root, &vu0::IDENTITY, &mut opacity, &mut out);
        out
    }

    fn walk_node(&self, n: usize, top: &M44, opacity: &mut Vec<f32>, out: &mut Vec<Draw>) {
        let node = &self.nodes[n];
        if !node.active {
            return;
        }
        // s_stack.Multiply(&m_matrix, true): the node's matrix under the stack's top
        let m = vu0::mul(top, &node.matrix);
        let pushed = node.opacity < 0.992_187_5;
        if pushed {
            let under = *opacity.last().unwrap();
            opacity.push(node.opacity * under);
        }
        if let Some(v) = node.visual {
            // C2DVisual::Render
            let mut o = *opacity.last().unwrap();
            let trans = if o < 1.0 {
                if o == 0.99 {
                    o = 1.0;
                }
                Some(o * 128.0)
            } else {
                None
            };
            out.push(Draw { obj: v, m, trans });
        }
        for &c in &node.children {
            self.walk_node(c, &m, opacity, out);
        }
        if pushed {
            opacity.pop();
        }
    }

    /// The node's place as the stack leaves it (its matrix under every parent's).
    pub fn world(&self, n: usize) -> M44 {
        let mut chain = vec![];
        let mut at = Some(n);
        while let Some(i) = at {
            chain.push(i);
            at = self.nodes[i].parent;
        }
        chain.iter().rev().fold(vu0::IDENTITY, |m, &i| vu0::mul(&m, &self.nodes[i].matrix))
    }
}

/// `CMatrix::ToQuat` (Shoemake: from the trace when it is positive, else from the largest diagonal
/// element), the quaternion as (x, y, z, w).
pub fn to_quat(m: &M44) -> [f32; 4] {
    let a = |r: usize, c: usize| m[4 * r + c];
    let tr = (a(0, 0) + a(1, 1)) + a(2, 2);
    let mut q = [0f32; 4];
    if tr > 0.0 {
        let s = (tr + 1.0).sqrt();
        q[3] = 0.5 * s;
        let s = 0.5 / s;
        q[0] = s * (a(1, 2) - a(2, 1));
        q[1] = s * (a(2, 0) - a(0, 2));
        q[2] = s * (a(0, 1) - a(1, 0));
    } else {
        const NEXT: [usize; 3] = [1, 2, 0];
        let mut i = 0;
        if a(1, 1) > a(0, 0) {
            i = 1;
        }
        if a(2, 2) > a(i, i) {
            i = 2;
        }
        let j = NEXT[i];
        let k = NEXT[j];
        let s = (((a(i, i) + 1.0) - a(j, j)) - a(k, k)).sqrt();
        q[i] = 0.5 * s;
        let s = 0.5 / s;
        q[j] = s * (a(j, i) + a(i, j));
        q[k] = s * (a(k, i) + a(i, k));
        q[3] = s * (a(j, k) - a(k, j));
    }
    q
}

/// `CMatrix::SetRotate(euler)`: the 3x3 part from angles (x, y, z).
pub fn set_rotate(m: &mut M44, e: [f32; 3]) {
    let (sx, cx) = (e[0].sin(), e[0].cos());
    let (sy, cy) = (e[1].sin(), e[1].cos());
    let (sz, cz) = (e[2].sin(), e[2].cos());
    m[0] = cz * cy + sz * (sy * sx);
    m[1] = sz * cx;
    m[2] = -cz * sy + cy * sz * sx;
    m[4] = -(cy * sz) + cz * (sy * sx);
    m[5] = cz * cx;
    m[6] = sz * sy + sx * (cz * cy);
    m[8] = cx * sy;
    m[9] = -sx;
    m[10] = cx * cy;
}

/// `CMatrix::Transform` of a point (row 3 the translation).
pub fn transform(m: &M44, p: [f32; 3]) -> [f32; 3] {
    vu0::transform3(m, &p)
}

/// What a drawn 2D object packets (`Draw(m, reloc)`), ready for its writer.
#[derive(Clone, Debug)]
pub enum Packet {
    /// `CRenderableString::Draw`: the string placed at the matrix's point (`SetPos` of its ints),
    /// `C2DString::Draw(mgr, 0, (int)p.z)` at that depth.
    Text { s: Str, font: Font, depth: i32 },
    /// `C2DBitmap::Draw(m, mgr)`: the bitmap through the matrix; its texture by name (`None`:
    /// untextured, the fader).
    Bitmap { b: Bitmap, m: M44, texture: Option<Vec<u8>> },
}

/// What the packets read besides the menu: the screen, the string tables, the faces (fonts.rdr
/// through the loaded libraries) and the design's font, the textures found.
pub struct Paint<'a> {
    pub scr: Screen,
    pub tables: &'a Tables,
    pub font: &'a dyn Fn(&[u8]) -> Option<Font>,
    pub menu_font: Vec<u8>,
    /// `PrepTexture`'s test: a handle with a texture.
    pub has_texture: &'a dyn Fn(&[u8]) -> bool,
    /// A UI variable's text as the string watching it gets it (`Add` then `Format`); `None`: not
    /// known.
    pub uivar: &'a dyn Fn(&crate::design::UiVarSpec) -> Option<Vec<u8>>,
    /// The objects' looks were ticked ([`crate::fe`] ran the frames): a glowing caption and a
    /// pulsing background draw at [`Obj2d::looks`]' alphas (refused otherwise).
    pub ticked: bool,
}

/// `C2DString::SetString(s, true)`: a caption starting `_` is a string table's id.
pub fn translate(tables: &Tables, caption: &[u8]) -> Vec<u8> {
    if caption.first() == Some(&b'_') {
        tables.string(tables.id(caption) as i32).to_vec()
    } else {
        caption.to_vec()
    }
}

impl Menu {
    /// The packets a walk's draw makes, in order: a button's background then its caption
    /// (`C3StateButton::Draw`: `DrawBackground`, then the caption at the matrix's point plus the
    /// text offset, `(int)` each, at its depth); any other object's one [`Menu::packet`].
    pub fn packets(&self, d: &Draw, p: &Paint) -> Result<Vec<Packet>, String> {
        let o = &self.objs[d.obj];
        let Kind::Button = o.kind else {
            return self.packet(d, p).map(|x| x.into_iter().collect());
        };
        let Some(Spec::Button {
            size,
            offset,
            caption,
            hcentered,
            font,
            states,
            ..
        }) = o.obj.as_ref().map(|o| &o.spec)
        else {
            return Err("a button without its spec".into());
        };
        if d.trans.is_some() {
            return Err("a translucent node's button (C2DButton's SetTrans)".into());
        }
        let st = &states[o.state];
        let mut out = vec![];
        // DrawBackground: the state's texture loaded at (0, 0, w, h); centred, placed about 0
        let (fw, fh) = (size[0] as f32, size[1] as f32);
        if !st.image.is_empty() && (p.has_texture)(&st.image) {
            let mut b = Bitmap::default();
            b.load(0.0, 0.0, fw, fh, None);
            if *hcentered {
                // SetPos(-(m_iWidth / 2), 0, (int)(w / 2), (int)h)
                let w = b.w;
                b.x = -(w / 2);
                b.y = 0;
                b.w = (fw / 2.0) as i32 - b.x;
                b.h = fh as i32;
            }
            if st.pulse != 0.0 && !p.ticked {
                return Err("a pulsing button background (its alpha is the ticks')".into());
            }
            b.set_trans(if st.pulse != 0.0 { o.looks.bg_trans } else { 128.0 });
            out.push(Packet::Bitmap {
                b,
                m: d.m,
                texture: Some(st.image.clone()),
            });
        }
        // the caption (InitButton: `_szCaption` the spec's caption, set and measured)
        if !caption.is_empty() {
            if st.glowy && !p.ticked {
                return Err("a glowing caption (its alpha is the ticks')".into());
            }
            let f = (p.font)(font.as_deref().unwrap_or(&p.menu_font)).ok_or("the caption's font")?;
            let at = transform(&d.m, [0.0; 3]);
            let text = translate(p.tables, caption);
            let mut s = Str::load(
                st.scale,
                &text,
                &f,
                (at[0] + offset[0] as f32) as i32 as f32,
                (at[1] + offset[1] as f32) as i32 as f32,
            );
            s.centered = *hcentered;
            s.color = [st.color[0], st.color[1], st.color[2], if p.ticked { o.looks.cap_trans } else { 100.0 }];
            s.update_pos(&f);
            if !s.text.is_empty() {
                out.push(Packet::Text {
                    s,
                    font: f,
                    depth: at[2] as i32,
                });
            }
        }
        Ok(out)
    }

    /// The packet a walk's draw makes: `Ok(None)` when the object draws nothing (its texture
    /// missing, an empty string), `Err` naming what is not modelled.
    pub fn packet(&self, d: &Draw, p: &Paint) -> Result<Option<Packet>, String> {
        let o = &self.objs[d.obj];
        let obj = o.obj.as_ref();
        match (&o.kind, obj.map(|o| &o.spec)) {
            (
                Kind::Text,
                Some(Spec::Text {
                    caption,
                    scale,
                    font,
                    hcentered,
                    right,
                    color,
                }),
            ) => {
                let f = (p.font)(font.as_deref().unwrap_or(&p.menu_font)).ok_or("the text's font")?;
                let at = transform(&d.m, [0.0; 3]);
                // LoadSpec: SetString(caption, true), then WatchUIVar's UpdateUIVar: Format(the
                // variable's value)
                let text = match (obj.unwrap().uivar, &obj.unwrap().var) {
                    (false, _) => translate(p.tables, caption),
                    (true, Some(v)) => {
                        let s = (p.uivar)(v).ok_or("a TEXT showing a UI variable this side does not know")?;
                        translate(p.tables, &crate::uivar::dollar(&s))
                    }
                    (true, None) => return Err("a UIVAR without a NAME".into()),
                };
                let mut s = Str::load(*scale, &text, &f, at[0] as i32 as f32, at[1] as i32 as f32);
                s.centered = *hcentered;
                s.right = *right;
                s.color[..3].copy_from_slice(color);
                if let Some(t) = d.trans {
                    s.color[3] = t;
                }
                if s.text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(Packet::Text {
                    s,
                    font: f,
                    depth: at[2] as i32,
                }))
            }
            (Kind::Image, Some(Spec::Image { filename, size, pulse })) => {
                if obj.unwrap().uivar {
                    return Err("an IMAGE naming its texture through a UI variable".into());
                }
                let name = filename.clone().unwrap_or_default();
                if !(p.has_texture)(&name) {
                    return Ok(None);
                }
                let mut b = Bitmap::default();
                b.load(0.0, 0.0, size[0] as f32, size[1] as f32, None);
                if pulse.is_some() {
                    // a pulsing bitmap's alpha is its Tick's (64 + 64 sin of the time): not modelled
                    return Err("a pulsing IMAGE (its alpha is the ticks')".into());
                }
                if let Some(t) = d.trans {
                    b.set_trans(t);
                }
                Ok(Some(Packet::Bitmap {
                    b,
                    m: d.m,
                    texture: Some(name),
                }))
            }
            (Kind::Background { texture }, _) => {
                let mut b = Bitmap::default();
                b.load(0.0, 0.0, 640.0, 448.0, None);
                if let Some(t) = d.trans {
                    b.set_trans(t);
                }
                Ok(Some(Packet::Bitmap {
                    b,
                    m: d.m,
                    texture: Some(texture.clone()),
                }))
            }
            (Kind::Fader, _) => {
                // the constructor: SetHasTexture(false), Load(0, 0, 640, 448, 0), black, SetTrans(128)
                let mut b = Bitmap::default();
                b.prim &= !0x10;
                b.load(0.0, 0.0, 640.0, 448.0, None);
                b.set_color(0.0, 0.0, 0.0);
                b.set_trans(128.0);
                if let Some(t) = d.trans {
                    b.set_trans(t);
                }
                Ok(Some(Packet::Bitmap { b, m: d.m, texture: None }))
            }
            (k, _) => Err(format!("{k:?}'s Draw")),
        }
    }
}
