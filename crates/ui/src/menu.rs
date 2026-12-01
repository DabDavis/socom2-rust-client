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
    /// (lane n7) The radio strips (`CRadioStrip`): each strip's object, its check boxes' objects (the
    /// SUBORDINATES in order), `m_choice`, `m_444` (LoadSpec's: the choice not yet shown), and each box's
    /// `m_checked`.
    pub radios: Vec<Radio>,
    /// (lane n7) The list boxes (`crate::listbox`).
    pub lists: Vec<crate::listbox::ListBox>,
}

/// See [`Menu::radios`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Radio {
    pub strip: usize,
    pub boxes: Vec<usize>,
    pub checked: Vec<bool>,
    pub choice: usize,
    pub fresh: bool,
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
            radios: vec![],
            lists: vec![],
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
            let mut kids = vec![];
            for ch in &c.children {
                kids.push(m.add_2d_node(ch));
            }
            if m.objs[k].kind == Kind::Other("LISTBOX")
                && let Some(raw) = c.raw.as_ref()
            {
                m.lists.push(crate::listbox::ListBox::from_spec(k, raw, c.var.as_ref().map(|v| v.name.clone())));
            }
            if m.objs[k].kind == Kind::Other("RADIOSTRIP") {
                m.radios.push(Radio { strip: k, checked: vec![false; kids.len()], boxes: kids, choice: 0, fresh: true });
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
    /// (lane n7) A C2DButton subclass kept as `Kind::Other` (CRadioStrip, CCheckBox): SetActive's
    /// ONACTIVATE is C2DButton's.
    pub fn is_subbutton(&self, o: usize) -> bool {
        matches!(self.objs[o].kind, Kind::Other("RADIOSTRIP") | Kind::Other("CHECKBOX"))
    }

    pub fn set_active(&mut self, o: usize) {
        if (self.objs[o].kind == Kind::Button || self.is_subbutton(o)) && self.can_input[o] {
            self.show(o, ACTIVE);
            self.activated.push(o);
        } else if self.objs[o].kind == Kind::Other("LISTBOX") {
            // CUIListBox::SetActive (no input test): its runs are the caller's (run_activated)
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
        if (self.objs[o].kind == Kind::Button || self.is_subbutton(o)) && self.can_input[o] {
            self.show(o, NORMAL);
        }
        if let Some(l) = self.lists.iter_mut().find(|l| l.obj == o) {
            l.pressed = false;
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
    /// active and, when it is one of the buttons, the active index. True when the node was found
    /// (the game plays the selection sound then).
    pub fn make_button_active(&mut self, name: &[u8]) -> bool {
        if self.buttons.is_empty() {
            return false;
        }
        self.set_normal(self.buttons[self.active_button]);
        let Some(node) = self.find_child(self.top, name, true) else {
            return false;
        };
        let Some(o) = self.nodes[node].visual else { return true };
        self.set_active(o);
        if let Some(i) = self.buttons.iter().position(|&b| b == o) {
            self.active_button = i;
        }
        true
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
    /// `CTeleType::Draw`: its string at depth 0, then its cursor (when shown and the text does not
    /// start with a space) -- an untextured bitmap from the pen's last place (`m_shortLength`,
    /// which the string's MakePacket leaves) -- with no matrix.
    Tty { s: Str, font: Font, cursor: Option<TtyCursor> },
    /// `zVid_Scissor(x0, y0, x1, y1)` (NTSC: the aspect 1): a SCISSOR_1 packet of its own.
    Scissor([i32; 4]),
}

/// A teletype's cursor as its Draw loads it (`m_cursor.Load(x + 2, y1, width + (x + 2), y2, 0)`,
/// x the pen's last place), its alpha the Tick's.
#[derive(Clone, Copy, Debug)]
pub struct TtyCursor {
    pub y1: f32,
    pub y2: f32,
    pub width: f32,
    pub trans: f32,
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
    /// The teletypes' typing by object (`ui::fe`'s `ttys`) and the pop-up's looks: what their
    /// Draws read (`None` / empty: not known, refused).
    pub ttys: &'a [Option<(crate::tty::Tty, std::rc::Rc<Font>)>],
    pub popup: Option<&'a crate::popup::Look>,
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
        if o.kind == Kind::Popup {
            return self.popup_packets(d, p);
        }
        if o.kind == Kind::Other("TELETYPE") {
            let mut out: Vec<Packet> = self.packet(d, p)?.into_iter().collect();
            if !out.is_empty() {
                out.push(Packet::Scissor([0, 0, 640, 448]));
            }
            return Ok(out);
        }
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
                // CImageSpec::CreateDisplayObj: the texture its UI variable names (String() of
                // Add(name, value)), else FILENAME; CPlainBmp::Draw loads the variable's again only
                // when it names another (it does not change here)
                let name = match (obj.unwrap().uivar, &obj.unwrap().var) {
                    (false, _) => filename.clone().unwrap_or_default(),
                    (true, Some(v)) => (p.uivar)(v).ok_or("an IMAGE naming its texture through a UI variable this side does not know")?,
                    (true, None) => return Err("a UIVAR without a NAME".into()),
                };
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
                // LoadFromDesign adds the node only when PrepTexture finds the texture (a menu
                // built without the test holds it anyway: dlgIntroScreen's " ")
                if !(p.has_texture)(texture) {
                    return Ok(None);
                }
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
            (Kind::Other("TELETYPE"), _) => self.tty_packet(d, p),
            (k, _) => Err(format!("{k:?}'s Draw")),
        }
    }

    /// `CTeleType::Draw`: the string at the matrix's point (`SetPos` of the ints, UpdatePos), its
    /// first lines skipped (`m_firstCharPos`) until the rest fit a window shorter than the text,
    /// at depth 0; the cursor after it (`TtyCursor`); `zVid_Scissor(0, 0, 640, 448)`. A window
    /// scrolled (`m_1a8`) scissors the string first: refused.
    fn tty_packet(&self, d: &Draw, p: &Paint) -> Result<Option<Packet>, String> {
        let Some(Some((t, font))) = p.ttys.get(d.obj) else {
            return Err("a TELETYPE whose typing this side does not hold".into());
        };
        if t.scroll != 0 {
            return Err("a scrolled TELETYPE (its window scissored)".into());
        }
        let font: &Font = font;
        let at = transform(&d.m, [0.0; 3]);
        let mut s = t.shown.clone();
        // the alpha: SetFont(the menu's font) at its making (128 times its opacity), the spec's
        // own font through LoadSpec's SetFont only while that left 128
        let menu = (p.font)(&p.menu_font).ok_or("the menu's font")?;
        let mut a = 128.0f32;
        if a == 128.0 {
            a = 128.0 * menu.opacity;
        }
        if t.own_font && a == 128.0 {
            a = 128.0 * font.opacity;
        }
        s.color[3] = a;
        if let Some(tr) = d.trans {
            s.color[3] = tr;
        }
        let scale = s.scale * font.scale_factor;
        let height = (font.display_bottom - font.display_top) as f32 * scale;
        let width = 8.0 * scale;
        s.posx = at[0] as i32 as f32;
        s.posy = at[1] as i32 as f32;
        s.update_pos(font);
        let nl = s.num_lines.unwrap_or(0);
        let total = (nl as f32 * s.spacing) as i32;
        let mut lines = nl - t.scroll;
        if t.window > 0 && t.window < total {
            let mut skip = 0usize;
            let mut i = 0usize;
            while lines as f32 * s.spacing > t.window as f32 {
                loop {
                    skip += 1;
                    let c = s.text.get(i).copied().unwrap_or(b'\n');
                    i += 1;
                    if c == b'\n' {
                        break;
                    }
                }
                lines -= 1;
            }
            s.first_char = skip;
        } else {
            s.first_char = 0;
        }
        if s.text.is_empty() {
            return Ok(None);
        }
        let cursor = (t.show_cursor && s.text[0] != b' ').then(|| {
            let base = at[1] + (lines + t.scroll) as f32 * s.spacing;
            TtyCursor {
                y1: -5.0 + (1.0 + base),
                y2: -5.0 + (base - height),
                width,
                trans: t.cursor_trans,
            }
        });
        Ok(Some(Packet::Tty { s, font: font.clone(), cursor }))
    }

    /// `CPopUpDialog::Draw`: the bitmap (its background at its size, through the matrix), with a
    /// valve the YES and NO buttons at their offsets from the matrix's point (C3StateButton::Draw:
    /// the background, the caption at its offset), the text's lines at its offset
    /// (`CWrappedText::Draw`: no window, each line at `y + lines * 20 - 3`, drawn while on the
    /// screen), `zVid_Scissor(0, 0, 640, 448)`.
    pub fn popup_packets(&self, d: &Draw, p: &Paint) -> Result<Vec<Packet>, String> {
        let l = p.popup.ok_or("the pop-up's looks are not known")?;
        if let Some(r) = &l.refused {
            return Err(r.clone());
        }
        if !l.set {
            return Err("a pop-up no command set up".into());
        }
        let mut out = vec![];
        let at = transform(&d.m, [0.0; 3]);
        if !(p.has_texture)(&l.background) {
            return Err("a pop-up without its background's texture".into());
        }
        let mut b = Bitmap::default();
        b.load(0.0, 0.0, l.size[0] as f32, l.size[1] as f32, None);
        if let Some(t) = d.trans {
            b.set_trans(t);
        }
        out.push(Packet::Bitmap {
            b,
            m: d.m,
            texture: Some(l.background.clone()),
        });
        let face = (p.font)(&p.menu_font).ok_or("the menu's font")?;
        let place = |x: f32, y: f32| {
            let mut m = vu0::IDENTITY;
            m[12] = x;
            m[13] = y;
            m[14] = at[2];
            m
        };
        if l.yesno {
            for bt in &l.buttons {
                let look = bt.shown.ok_or("a pop-up button no look was shown in")?;
                let m = place(at[0] + bt.pos[0] as f32, at[1] + bt.pos[1] as f32);
                let tex = &bt.tex[look];
                if !tex.is_empty() && (p.has_texture)(tex) {
                    let mut b = Bitmap::default();
                    b.load(0.0, 0.0, bt.size[0], bt.size[1], None);
                    if bt.centered {
                        let w = b.w;
                        b.x = -(w / 2);
                        b.y = 0;
                        b.w = (bt.size[0] / 2.0) as i32 - b.x;
                        b.h = bt.size[1] as i32;
                    }
                    out.push(Packet::Bitmap { b, m, texture: Some(tex.clone()) });
                }
                if let Some(c) = &bt.caption {
                    let q = transform(&m, [0.0; 3]);
                    let mut s = Str::load(
                        bt.scale,
                        &translate(p.tables, c),
                        &face,
                        (q[0] + bt.text[0] as f32) as i32 as f32,
                        (q[1] + bt.text[1] as f32) as i32 as f32,
                    );
                    s.centered = bt.centered;
                    s.color = [bt.color[look][0], bt.color[look][1], bt.color[look][2], bt.cap_trans];
                    s.update_pos(&face);
                    if !s.text.is_empty() {
                        out.push(Packet::Text { s, font: face.clone(), depth: q[2] as i32 });
                    }
                }
            }
        }
        // the text (CWrappedText: its spacing CRenderableString's height, 20 from Load)
        let lf = (p.font)(&l.face).ok_or("the pop-up text's font")?;
        let spacing = 20.0f32;
        let (x, y) = (at[0] + l.text_off[0] as f32, at[1] + l.text_off[1] as f32);
        let mut lines = 0;
        for mut s in crate::popup::wrap(&l.text, &lf, l.scale, l.width, spacing, l.line_color) {
            s.posx = x as i32 as f32;
            s.posy = (y + lines as f32 * spacing - 3.0) as i32 as f32;
            let yy = (s.posy + s.off[1]) as i32;
            let n = s.num_lines.unwrap_or(0);
            if yy > 0 && (yy as u32) < 448 {
                out.push(Packet::Text { s, font: lf.clone(), depth: at[2] as i32 });
            }
            lines += if n > 0 { n } else { 1 };
        }
        out.push(Packet::Scissor([0, 0, 640, 448]));
        Ok(out)
    }
}
