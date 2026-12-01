//! A dialog's design (`zui/zui_spec.cpp` CGameDlgDesign::LoadFromRdr, read by zui.cpp's
//! LoadDlgDesign from `<name>` under data/common/zrdr/dialog: the front end's reader archives):
//! the libraries, the font, the background (an image, or a film), the script libraries, the
//! menu's ANIMATIONS (what a pad button or an event starts: `ParseButtonAnim`), the CONTROLS and
//! OBJECTS (each a spec by its TYPE: `GetControlSpec` / `GetObjectSpec`), the MODELS.
//!
//! The specs are read in full for TEXT and the buttons (BUTTON, HANDLERBUTTON: their states and
//! actions, a handler's SUBORDINATE); the other types are kept by type and placement. Where the game
//! would read what the rdr does not hold, this refuses (`None`): a library named through a UI
//! variable (`LIBRARIES UIVAR <name>`: the manager's run-time value), an EVENT that is no string, a
//! glow without its RANGE pair, a subordinate without XPOS/YPOS (stack garbage).

use gamez::rdr::{self, Value};

/// zinput.h's PAD_BUTTON.
pub const PAD_NAMES: [&str; 16] = [
    "START",
    "SELECT",
    "RIGHT",
    "LEFT",
    "UP",
    "DOWN",
    "TRIANGLE",
    "CIRCLE",
    "SQUARE",
    "CROSS",
    "TRIGGER_R1",
    "TRIGGER_R2",
    "TRIGGER_L1",
    "TRIGGER_L2",
    "RIGHT_STICK",
    "LEFT_STICK",
];
pub const PAD_UP: u8 = 4;
pub const PAD_DOWN: u8 = 5;
pub const PAD_TRIANGLE: u8 = 6;
pub const PAD_CROSS: u8 = 9;

/// ActionItem::EVENT's names in ParseButtonAnim's order, with their values.
const EVENTS: [(&str, u8); 63] = [
    ("ONSTART", 0),
    ("ONEXIT", 1),
    ("ONACTIVATE", 2),
    ("ONMPEGEND", 3),
    ("MP_JOIN_ROOM", 4),
    ("ON_SKB_APPLY", 14),
    ("ON_SKB_APPLY2", 15),
    ("ON_STATE_POP", 13),
    ("ON_SKB_CLOSE", 16),
    ("MP_PLAYER_NOT_FOUND", 5),
    ("MP_SUCCESS", 6),
    ("MP_CREATE_CLAN_SUCCESS", 7),
    ("MP_CREATE_CLAN_FAILURE", 8),
    ("MP_DISBAND_CLAN_SUCCESS", 9),
    ("MP_DISBAND_CLAN_FAILURE", 10),
    ("MP_MEDIUS_ERROR", 11),
    ("MP_MEDIUS_HAS_INVITES", 12),
    ("ON_LOAD_COMPLETE", 17),
    ("ON_CLIENT_CONNECT", 18),
    ("ON_FORCE_NEW_DB", 19),
    ("ON_LADDER_REFRESH", 20),
    ("ON_TTY_DONE", 21),
    ("MP_MEDIUS_JOIN_GAME_FAILURE", 22),
    ("MP_MEDIUS_READY_TO_CONNECT", 23),
    ("MP_PLAYER_ALREADY_MEMBER", 24),
    ("MP_VERSION_NUMBER_ERROR", 25),
    ("MP_LEADERSHIP_TRANSFER_SUCCESS", 26),
    ("MEMCARD_ERROR", 27),
    ("MP_MEDIUS_BECAME_LEADER", 28),
    ("ON_SKB_CANCEL", 29),
    ("NETCNF_ERROR", 30),
    ("MP_MEDIUS_JOIN_ROOM_FAILURE", 31),
    ("MP_PLAYER_IS_LEADER", 32),
    ("MP_CLAN_DISBANDED", 33),
    ("MP_INVALID_PASSWORD", 34),
    ("MP_PLAYER_ALREADY_INVITED", 35),
    ("MP_PLAYER_LOGGED_IN", 36),
    ("MP_FILTER_FAILURE", 37),
    ("ONFOCUS", 43),
    ("MP_GAME_NAME_EXISTS", 38),
    ("LOADED_FROM_MEMCARD", 39),
    ("SLIDER_MOVED", 40),
    ("ONSCROLL", 41),
    ("ONSCROLL_END", 42),
    ("USBKBD_ENTER", 44),
    ("MP_BANNED_FROM_GAME", 45),
    ("ON_UPDATE_UIVAR", 46),
    ("CLAN_MESSAGE_ID_ERR", 47),
    ("CLAN_MESSAGE_EMPTY", 48),
    ("MP_PLAYER_IS_FRIEND", 49),
    ("MP_FRIEND_CONFIRMATION_REQUESTED", 50),
    ("MP_EJECT_SPECTATOR", 51),
    ("MP_EIGHTY_READY", 52),
    ("MP_DNAS_ERROR", 53),
    ("MP_DOWNLOAD_ERROR", 54),
    ("MP_MEDIUS_FILE_DOES_NOT_EXIST", 55),
    ("MP_CLAN_FULL", 56),
    ("MEMCARD_STATUS", 57),
    ("MP_SYSTEM_MESSAGE", 58),
    ("PLAYER_IS_IGNORED", 59),
    ("MP_RANDOM_GAME_FOUND", 60),
    ("HDD_ERROR", 61),
    ("MP_IGNORE_LIST_FULL", 62),
];

/// An `ActionItem`: a pad button in a state (`event` false: `code` the PAD_BUTTON, `state` the
/// KEY_STATE -- UP 0, FALLING 1, DOWN 2, RISING 3) or an event (`code` its value), and the ZAnim
/// animation it starts with its argument.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub event: bool,
    pub animation: Option<Vec<u8>>,
    pub argument: Option<Vec<u8>>,
    pub state: u8,
    pub code: u8,
}

/// `GetButton`.
fn button(name: Option<&[u8]>) -> u8 {
    let Some(n) = name else { return 0 };
    let t = [
        ("START", 0u8),
        ("SELECT", 1),
        ("TRIANGLE", 6),
        ("CROSS", 9),
        ("SQUARE", 8),
        ("CIRCLE", 7),
        ("UP", 4),
        ("DOWN", 5),
        ("LEFT", 3),
        ("RIGHT", 2),
        ("TRIGGER_L1", 12),
        ("TRIGGER_L2", 13),
        ("TRIGGER_R1", 10),
        ("TRIGGER_R2", 11),
    ];
    t.iter().find(|(s, _)| s.as_bytes() == n).map_or(0, |&(_, v)| v)
}

/// `zrdr_findstring`.
pub fn findstring<'a>(rdr: &'a Value, tag: &[u8]) -> Option<&'a [u8]> {
    let t = rdr::findtag(rdr, tag)?.value()?;
    if t.ty == rdr::STRING {
        return t.string();
    }
    if t.ty == rdr::ARRAY {
        return t.item(0).and_then(Value::string);
    }
    None
}

fn has(rdr: &Value, tag: &[u8]) -> bool {
    rdr::findtag(rdr, tag).is_some()
}

/// `ParseButtonAnim`.
pub fn parse_action(rdr: &Value) -> Option<Action> {
    let anim = findstring(rdr, b"ANIMATION").map(<[u8]>::to_vec);
    let arg = findstring(rdr, b"ARGUMENT").map(<[u8]>::to_vec);
    let state = findstring(rdr, b"STATE");
    let mut a = Action {
        event: false,
        animation: None,
        argument: None,
        state: 1,
        code: 16,
    };
    if has(rdr, b"BUTTON") {
        a.code = button(findstring(rdr, b"BUTTON"));
        a.state = match state {
            Some(b"UP") => 0,
            Some(b"DOWN") => 2,
            Some(b"RISING") => 3,
            _ => 1,
        };
        a.animation = anim;
        a.argument = arg;
    } else if has(rdr, b"EVENT") {
        let name = findstring(rdr, b"EVENT")?;
        a.event = true;
        a.code = EVENTS.iter().find(|(s, _)| s.as_bytes() == name).map_or(0, |e| e.1);
        a.animation = anim;
        a.argument = arg;
    }
    Some(a)
}

/// A `ButtonState`.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonState {
    pub image: Vec<u8>,
    pub glow: [f32; 2],
    pub glowy: bool,
    pub pulse: f32,
    pub glow_time: f32,
    pub color: [f32; 3],
    pub scale: f32,
}

/// The spec's own fields, by type.
#[derive(Clone, Debug, PartialEq)]
pub enum Spec {
    /// CTextSpec: CAPTION, SCALE, a FONT, HCENTERED / RIGHT_JUSTIFIED, COLOR.
    Text {
        caption: Vec<u8>,
        scale: f32,
        font: Option<Vec<u8>>,
        hcentered: bool,
        right: bool,
        color: [f32; 3],
    },
    /// CButtonSpec (and a handler button's): its size, offset, scale, caption, states and actions.
    Button {
        handler: bool,
        size: [i32; 2],
        offset: [i32; 2],
        scale: f32,
        caption: Vec<u8>,
        hcentered: bool,
        font: Option<Vec<u8>>,
        /// pressed, active, normal, disabled
        states: Box<[ButtonState; 4]>,
        actions: Vec<Action>,
    },
    /// CImageSpec: FILENAME, SIZE (or XSIZE and YSIZE), a PULSE rate. `pulse`: `Some` when the
    /// tag is there, its rate `None` when no real follows it (the member is then the heap's).
    Image {
        filename: Option<Vec<u8>>,
        size: [i32; 2],
        pulse: Option<Option<f32>>,
    },
    /// Another type, kept by its `GetType()` name.
    Other(&'static str),
}

/// A `CUIVariableSpec` (zui_cleanup.cpp): the NAME, the VALUE (an array of one taken as its item).
#[derive(Clone, Debug, PartialEq)]
pub struct UiVarSpec {
    pub name: Vec<u8>,
    pub value: Option<rdr::Value>,
    /// (lane n12) LONGEVITY: zui.h's `UIVL_*` (temporary unless PERMANENT or PERSISTENT).
    pub longevity: u8,
}

/// `CDlgObjSpec`'s UI variable, if the spec declares one.
pub fn ui_var_spec(spec: &Value) -> Option<UiVarSpec> {
    let b = rdr::findtag(spec, b"UIVAR")?.value()?;
    let name = findstring(b, b"NAME")?.to_vec();
    let mut value = rdr::findtag(b, b"VALUE").and_then(|f| f.value());
    if let Some(v) = value
        && v.ty == rdr::ARRAY
        && v.count() == 1
    {
        value = v.item(0);
    }
    let longevity = match findstring(b, b"LONGEVITY") {
        Some(x) if x.eq_ignore_ascii_case(b"PERSISTENT") => crate::equip::UIVL_PERSISTENT,
        Some(x) if x.eq_ignore_ascii_case(b"PERMANENT") => crate::equip::UIVL_PERMANENT,
        _ => crate::equip::UIVL_TEMPORARY,
    };
    Some(UiVarSpec {
        name,
        value: value.cloned(),
        longevity,
    })
}

/// A `CDesignDlgObj`.
#[derive(Clone, Debug, PartialEq)]
pub struct Obj {
    pub name: Vec<u8>,
    pub child_of: Vec<u8>,
    pub x: i32,
    pub y: i32,
    pub opacity: f32,
    /// The spec declares a UIVAR.
    pub uivar: bool,
    /// The UIVAR block (`CUIVariableSpec`): its NAME and VALUE.
    pub var: Option<UiVarSpec>,
    pub spec: Spec,
    /// A handler button's SUBORDINATE.
    pub children: Vec<Obj>,
    /// (lane n7) The spec's rdr whole (the MP controls -- RADIOSTRIP, CHECKBOX, LISTBOX -- read
    /// their own fields from it), and a CButtonSpec subclass's button fields (`Spec::Button`).
    pub raw: Option<Value>,
    pub button: Option<Box<Spec>>,
}

impl Obj {
    pub fn type_name(&self) -> &'static str {
        match &self.spec {
            Spec::Text { .. } => "TEXT",
            Spec::Button { handler: false, .. } => "BUTTON",
            Spec::Button { handler: true, .. } => "HANDLERBUTTON",
            Spec::Image { .. } => "IMAGE",
            Spec::Other(t) => t,
        }
    }
}

const OBJECT_TYPES: [&str; 8] = [
    "TEXT",
    "IMAGE",
    "TELETYPE",
    "WRAPPEDTEXT",
    "PROGRESSBAR",
    "COUNTER",
    "CLOCK",
    "SECURETEXT",
];
const CONTROL_TYPES: [&str; 8] = [
    "BUTTON",
    "SCROLLINGTEXT",
    "HANDLERBUTTON",
    "LISTBOX",
    "SLIDERBAR",
    "CHECKBOX",
    "RADIOSTRIP",
    "MAPCONTROL",
];

fn find_real(rdr: &Value, tag: &[u8], def: f32) -> f32 {
    let mut v = [def];
    rdr::find_real(rdr, tag, &mut v);
    v[0]
}

fn find_ipnt(rdr: &Value, tag: &[u8], out: &mut [i32; 2]) {
    rdr::find_int(rdr, tag, out);
}

fn text_spec(rdr: &Value) -> Spec {
    let caption = findstring(rdr, b"CAPTION").unwrap_or(b"").to_vec();
    let scale = find_real(rdr, b"SCALE", 1.0);
    let font = findstring(rdr, b"FONT").map(<[u8]>::to_vec);
    let (mut hc, mut rj) = (false, false);
    if has(rdr, b"HCENTERED") {
        hc = true;
        rj = false;
    }
    if has(rdr, b"RIGHT_JUSTIFIED") {
        hc = false;
        rj = true;
    }
    let color = if has(rdr, b"COLOR") {
        // (findPNT3D failing leaves the member unset: refused by the caller's None below)
        rdr::find_pnt3d(rdr, b"COLOR").unwrap_or([f32::NAN; 3])
    } else {
        [128.0; 3]
    };
    Spec::Text {
        caption,
        scale,
        font,
        hcentered: hc,
        right: rj,
        color,
    }
}

/// `zrdr_IsComplex`: an array among the items.
fn complex(v: &Value) -> bool {
    v.items().iter().any(|i| i.ty == rdr::ARRAY)
}

fn button_state(rdr: &Value, key: &[u8], scale: f32, disabled: bool) -> Option<ButtonState> {
    let mut s = ButtonState {
        image: vec![],
        glow: [0.0; 2],
        glowy: false,
        pulse: 0.0,
        glow_time: 0.0,
        color: [128.0; 3],
        scale,
    };
    let state = rdr::findtag(rdr, key).and_then(|f| f.value());
    if let Some(st) = state
        && complex(st)
    {
        // ButtonState::Parse
        s.image = findstring(st, b"IMAGE").unwrap_or(b"").to_vec();
        if let Some(c) = rdr::find_pnt3d(st, b"TEXT_COLOR") {
            s.color = c;
        }
        s.pulse = find_real(st, b"PULSE", s.pulse);
        s.scale = find_real(st, b"SCALE", s.scale);
        if let Some(g) = rdr::findtag(st, b"TEXT_GLOW").and_then(|f| f.value()) {
            s.glowy = true;
            let mut r = [0f32; 2];
            if !rdr::find_real(g, b"RANGE", &mut r) {
                return None;
            }
            s.glow = r;
            s.glow_time = find_real(g, b"TIME", s.glow_time);
        }
        return Some(s);
    }
    if !disabled {
        s.image = findstring(rdr, key).unwrap_or(b"").to_vec();
    }
    let glow_key = [key, b"GLOW"].concat();
    if let Some(g) = rdr::findtag(rdr, &glow_key).and_then(|f| f.value()) {
        s.glowy = true;
        let mut r = [0i32; 2];
        if !rdr::find_int(g, b"RANGE", &mut r) {
            return None;
        }
        s.glow = [r[0] as f32, r[1] as f32];
        s.glow_time = find_real(g, b"TIME", s.glow_time);
    }
    let color_key = [key, b"_COLOR"].concat();
    if has(rdr, &color_key) {
        s.color = rdr::find_pnt3d(rdr, &color_key)?;
    }
    Some(s)
}

fn button_spec(rdr: &Value, handler: bool) -> Option<(Spec, Vec<Obj>)> {
    let mut size = [0i32; 2];
    let mut offset = [0i32; 2];
    let mut x = [0];
    if rdr::find_int(rdr, b"XSIZE", &mut x) {
        size[0] = x[0];
    }
    if rdr::find_int(rdr, b"YSIZE", &mut x) {
        size[1] = x[0];
    }
    find_ipnt(rdr, b"SIZE", &mut size);
    if rdr::find_int(rdr, b"XOFFSET", &mut x) {
        offset[0] = x[0];
    }
    if rdr::find_int(rdr, b"YOFFSET", &mut x) {
        offset[1] = x[0];
    }
    find_ipnt(rdr, b"OFFSET", &mut offset);
    let scale = find_real(rdr, b"SCALE", 1.0);
    let caption = findstring(rdr, b"CAPTION").unwrap_or(b"").to_vec();
    let normal = button_state(rdr, b"NORMAL", scale, false)?;
    let active = button_state(rdr, b"ACTIVE", scale, false)?;
    let pressed = button_state(rdr, b"PRESSED", scale, false)?;
    let disabled = button_state(rdr, b"DISABLED", scale, true)?;
    let hcentered = has(rdr, b"HCENTERED");
    let font = findstring(rdr, b"FONT").map(<[u8]>::to_vec);
    let mut actions = vec![];
    if let Some(a) = rdr::findtag(rdr, b"ANIMATIONS").and_then(|f| f.value()) {
        for it in a.items() {
            actions.push(parse_action(it)?);
        }
    }
    let mut children = vec![];
    if handler && let Some(sub) = rdr::findtag(rdr, b"SUBORDINATE").and_then(|f| f.value()) {
        let name = findstring(sub, b"NAME");
        let ty = findstring(sub, b"TYPE");
        let (mut xx, mut yy) = ([0], [0]);
        let hx = rdr::find_int(sub, b"XPOS", &mut xx);
        let hy = rdr::find_int(sub, b"YPOS", &mut yy);
        if let Some(spec_rdr) = rdr::findtag(sub, b"SPEC").and_then(|f| f.value())
            && let Some((spec, kids)) = control_spec(spec_rdr, ty)?
        {
            if !(hx && hy) {
                return None;
            }
            children.push(Obj {
                name: set_name(name),
                child_of: vec![],
                x: xx[0],
                y: yy[0],
                opacity: 1.0,
                uivar: has(spec_rdr, b"UIVAR"),
                var: ui_var_spec(spec_rdr),
                spec,
                children: kids,
                raw: None,
                button: None,
            });
        }
    }
    Some((
        Spec::Button {
            handler,
            size,
            offset,
            scale,
            caption,
            hcentered,
            font,
            states: Box::new([pressed, active, normal, disabled]),
            actions,
        },
        children,
    ))
}

/// CRadioStripSpec's SUBORDINATES: each item's spec by its TYPE, placed (XPOS/YPOS read into
/// uninitialised ints: refused when absent), named, its CHILDOF read from its SPEC block.
fn radio_items(rdr: &Value) -> Option<Vec<Obj>> {
    let mut out = vec![];
    let Some(subs) = rdr::findtag(rdr, b"SUBORDINATES").and_then(|f| f.value()) else {
        return Some(out);
    };
    for item in subs.items() {
        let name = findstring(item, b"NAME");
        let ty = findstring(item, b"TYPE");
        let (mut x, mut y) = ([0], [0]);
        let hx = rdr::find_int(item, b"XPOS", &mut x);
        let hy = rdr::find_int(item, b"YPOS", &mut y);
        let Some(spec_rdr) = rdr::findtag(item, b"SPEC").and_then(|f| f.value()) else {
            continue;
        };
        if let Some((spec, children)) = control_spec(spec_rdr, ty)? {
            if !(hx && hy) {
                return None;
            }
            out.push(Obj {
                name: set_name(name),
                child_of: findstring(spec_rdr, b"CHILDOF").unwrap_or(b"").to_vec(),
                x: x[0],
                y: y[0],
                opacity: 1.0,
                uivar: has(spec_rdr, b"UIVAR"),
                var: ui_var_spec(spec_rdr),
                button: match &spec {
                    Spec::Other("CHECKBOX") | Spec::Other("RADIOSTRIP") => button_spec(spec_rdr, false).map(|b| Box::new(b.0)),
                    _ => None,
                },
                raw: matches!(spec, Spec::Other(_)).then(|| spec_rdr.clone()),
                spec,
                children,
            });
        }
    }
    Some(out)
}

/// `SetName`: "unnamed" for none or empty.
fn set_name(name: Option<&[u8]>) -> Vec<u8> {
    match name {
        Some(n) if !n.is_empty() => n.to_vec(),
        _ => b"unnamed".to_vec(),
    }
}

/// `CImageSpec::CImageSpec`: FILENAME (`zrdr_findstring`), SIZE as an IPNT2D, then XSIZE and
/// YSIZE over it, PULSE's rate when the tag is there.
fn image_spec(rdr: &Value) -> Spec {
    let mut size = [0, 0];
    find_ipnt(rdr, b"SIZE", &mut size);
    let mut x = [size[0]];
    rdr::find_int(rdr, b"XSIZE", &mut x);
    let mut y = [size[1]];
    rdr::find_int(rdr, b"YSIZE", &mut y);
    let pulse = has(rdr, b"PULSE").then(|| {
        let mut r = [0.0];
        rdr::find_real(rdr, b"PULSE", &mut r).then_some(r[0])
    });
    Spec::Image {
        filename: findstring(rdr, b"FILENAME").map(<[u8]>::to_vec),
        size: [x[0], y[0]],
        pulse,
    }
}

/// `GetObjectSpec`: `Ok(None)` for no such type (the object is skipped).
fn object_spec(rdr: &Value, ty: Option<&[u8]>) -> Option<Option<(Spec, Vec<Obj>)>> {
    let Some(ty) = ty else { return Some(None) };
    let Some(t) = OBJECT_TYPES.iter().find(|t| t.as_bytes() == ty) else {
        return Some(None);
    };
    if *t == "TEXT" {
        let s = text_spec(rdr);
        if let Spec::Text { color, .. } = &s
            && color[0].is_nan()
        {
            return None;
        }
        return Some(Some((s, vec![])));
    }
    if *t == "IMAGE" {
        return Some(Some((image_spec(rdr), vec![])));
    }
    Some(Some((Spec::Other(t), vec![])))
}

/// `GetControlSpec`.
fn control_spec(rdr: &Value, ty: Option<&[u8]>) -> Option<Option<(Spec, Vec<Obj>)>> {
    let Some(tyb) = ty else { return Some(None) };
    if let Some(t) = CONTROL_TYPES.iter().find(|t| t.as_bytes() == tyb) {
        return match *t {
            "BUTTON" => button_spec(rdr, false).map(Some),
            "HANDLERBUTTON" => button_spec(rdr, true).map(Some),
            // CButtonSpec's subclasses, kept by type (their button fields read for the refusals)
            "CHECKBOX" => button_spec(rdr, false).map(|_| Some((Spec::Other(t), vec![]))),
            "RADIOSTRIP" => {
                button_spec(rdr, false)?;
                Some(Some((Spec::Other(t), radio_items(rdr)?)))
            }
            _ => Some(Some((Spec::Other(t), vec![]))),
        };
    }
    object_spec(rdr, ty)
}

/// `LoadDlgObjects`.
fn objects(rdr: &Value, tag: &[u8], control: bool) -> Option<Vec<Obj>> {
    let mut out = vec![];
    let Some(list) = rdr::findtag(rdr, tag).and_then(|f| f.value()) else {
        return Some(out);
    };
    for item in list.items() {
        let name = findstring(item, b"NAME");
        let ty = findstring(item, b"TYPE");
        let (mut x, mut y) = ([0], [0]);
        rdr::find_int(item, b"XPOS", &mut x);
        rdr::find_int(item, b"YPOS", &mut y);
        let opacity = find_real(item, b"OPACITY", 1.0);
        let Some(spec_rdr) = rdr::findtag(item, b"SPEC").and_then(|f| f.value()) else {
            continue;
        };
        let got = if control {
            control_spec(spec_rdr, ty)?
        } else {
            object_spec(spec_rdr, ty)?
        };
        if let Some((spec, children)) = got {
            out.push(Obj {
                name: set_name(name),
                child_of: findstring(item, b"CHILDOF").unwrap_or(b"").to_vec(),
                x: x[0],
                y: y[0],
                opacity,
                uivar: has(spec_rdr, b"UIVAR"),
                var: ui_var_spec(spec_rdr),
                button: match &spec {
                    Spec::Other("CHECKBOX") | Spec::Other("RADIOSTRIP") => button_spec(spec_rdr, false).map(|b| Box::new(b.0)),
                    _ => None,
                },
                raw: matches!(spec, Spec::Other(_)).then(|| spec_rdr.clone()),
                spec,
                children,
            });
        }
    }
    Some(out)
}

/// A `CDlgDesignModel` (ROTX, ROTY and ROTZ all read into `rot_x`, each `FindReal` with a default:
/// ROTZ's, or 0, is what stays).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub name: Vec<u8>,
    pub model: Vec<u8>,
    pub azimuth: f32,
    pub elev: f32,
    pub distance: f32,
    pub rot_x: f32,
    pub use_model_uivar: bool,
}

/// A `CGameDlgDesign`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Design {
    pub libraries: Vec<Vec<u8>>,
    pub font: Vec<u8>,
    pub background: Vec<u8>,
    /// IMAGE 0, MPEG 1, MPEG_LOOPING 2.
    pub background_type: u8,
    pub font_lib: bool,
    pub uses_memcard: bool,
    pub scripts: Vec<Vec<u8>>,
    pub actions: Vec<Action>,
    pub controls: Vec<Obj>,
    pub objects: Vec<Obj>,
    pub models: Vec<Model>,
    /// The TELETYPE objects' specs, by object name (`CTtySpec`), in the lists' order.
    pub ttys: Vec<(Vec<u8>, TtySpec)>,
}

/// A `CTtySpec`: the text spec's scale, caption and font, then MAXHEIGHT (-1), PULSERATE, SPACING,
/// INTERVAL, MAXLENGTH, NOCURSOR, FADECURSOR.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TtySpec {
    pub caption: Vec<u8>,
    pub scale: f32,
    pub font: Option<Vec<u8>>,
    pub max_height: i32,
    pub pulse_rate: f32,
    pub spacing: f32,
    pub interval: f32,
    pub max_length: f32,
    pub no_cursor: bool,
    pub fade_cursor: bool,
    /// CTextSpec's (the base): HCENTERED / RIGHT_JUSTIFIED, COLOR.
    pub hcentered: bool,
    pub right: bool,
    pub color: [f32; 3],
}

/// The TELETYPEs of a list (`CONTROLS` or `OBJECTS`): each item's SPEC read as `CTtySpec(rdr)`.
fn tty_specs(rdr: &Value, tag: &[u8], out: &mut Vec<(Vec<u8>, TtySpec)>) {
    let Some(list) = rdr::findtag(rdr, tag).and_then(|f| f.value()) else { return };
    for item in list.items() {
        if findstring(item, b"TYPE") != Some(b"TELETYPE") {
            continue;
        }
        let Some(sp) = rdr::findtag(item, b"SPEC").and_then(|f| f.value()) else { continue };
        let mut h = [-1i32];
        rdr::find_int(sp, b"MAXHEIGHT", &mut h);
        let Spec::Text { hcentered, right, color, .. } = text_spec(sp) else { unreachable!() };
        out.push((
            set_name(findstring(item, b"NAME")),
            TtySpec {
                caption: findstring(sp, b"CAPTION").unwrap_or(b"").to_vec(),
                scale: find_real(sp, b"SCALE", 1.0),
                font: findstring(sp, b"FONT").map(<[u8]>::to_vec),
                max_height: h[0],
                pulse_rate: find_real(sp, b"PULSERATE", 0.0),
                spacing: find_real(sp, b"SPACING", 0.0),
                interval: find_real(sp, b"INTERVAL", 0.0),
                max_length: find_real(sp, b"MAXLENGTH", 0.0),
                no_cursor: has(sp, b"NOCURSOR"),
                fade_cursor: has(sp, b"FADECURSOR"),
                hcentered,
                right,
                color,
            },
        ));
    }
}

impl Design {
    /// `LoadFromRdr` with no UI variables: a library named through one is refused (`None`).
    pub fn load(rdr: &Value) -> Option<Design> {
        Design::load_with(rdr, &|_| None)
    }

    /// `LoadFromRdr`. `uivar` answers a UI variable's string (`theUIVarManager.Add(name, 0,
    /// UIVL_TEMPORARY)`: `Some(Some(s))` a string variable, `Some(None)` one of another type -- the
    /// library is then the word `UIVAR` itself, as the game leaves it); `None` refuses the design.
    pub fn load_with(rdr: &Value, uivar: &dyn Fn(&[u8]) -> Option<Option<Vec<u8>>>) -> Option<Design> {
        let mut libraries = vec![];
        if let Some(l) = findstring(rdr, b"LIBRARY") {
            libraries.push(l.to_vec());
        }
        if let Some(libs) = rdr::findtag(rdr, b"LIBRARIES").and_then(|f| f.value()) {
            let items = libs.items();
            let mut i = 0;
            while i < items.len() {
                let mut name = items[i].string()?.to_vec(); // (strcasecmp of a null name: the game faults)
                if name.eq_ignore_ascii_case(b"UIVAR") && i + 1 < items.len() {
                    i += 1;
                    if let Some(var) = items[i].string() {
                        if let Some(v) = uivar(var)? {
                            name = v;
                        }
                    }
                }
                libraries.push(name);
                i += 1;
            }
        }
        let uses_memcard = has(rdr, b"USES_MEMCARD");
        let font = findstring(rdr, b"FONT").unwrap_or(b"").to_vec();
        let font_lib = !has(rdr, b"NOFONTLIB");
        let (mut background, mut background_type) = (vec![], 0);
        if let Some(bg) = rdr::findtag(rdr, b"BACKGROUND").and_then(|f| f.value()) {
            if let Some(t) = findstring(bg, b"TYPE") {
                if t.eq_ignore_ascii_case(b"IMAGE") {
                    background_type = 0;
                } else if t.eq_ignore_ascii_case(b"MPEG") {
                    background_type = 1;
                } else if t.eq_ignore_ascii_case(b"MPEG_LOOPING") {
                    background_type = 2;
                }
            }
            background = findstring(bg, b"FILENAME").unwrap_or(b"").to_vec();
        }
        let mut actions = vec![];
        if let Some(a) = rdr::findtag(rdr, b"ANIMATIONS").and_then(|f| f.value()) {
            for it in a.items() {
                actions.push(parse_action(it)?);
            }
        }
        let controls = objects(rdr, b"CONTROLS", true)?;
        let objs = objects(rdr, b"OBJECTS", false)?;
        let mut scripts = vec![];
        if let Some(s) = rdr::findtag(rdr, b"SCRIPT_LIBRARY").and_then(|f| f.value()) {
            for it in s.items() {
                if let Some(n) = it.string() {
                    scripts.push(n.to_vec());
                }
            }
        }
        let mut models = vec![];
        if let Some(m) = rdr::findtag(rdr, b"MODELS").and_then(|f| f.value()) {
            for it in m.items() {
                // m_rotX = FindReal(ROTX), then FindReal(ROTY), then FindReal(ROTZ): each with its own
                // default, so ROTZ's (or 0) is what stays
                let rot = find_real(it, b"ROTZ", 0.0);
                models.push(Model {
                    name: findstring(it, b"NAME").unwrap_or(b"").to_vec(),
                    model: findstring(it, b"MODEL").unwrap_or(b"").to_vec(),
                    azimuth: find_real(it, b"AZIMUTH", 0.0),
                    elev: find_real(it, b"ELEV", 0.0),
                    distance: find_real(it, b"DISTANCE", 20.0),
                    rot_x: rot,
                    use_model_uivar: has(it, b"USEMODELUIVAR"),
                });
            }
        }
        Some(Design {
            libraries,
            font,
            background,
            background_type,
            font_lib,
            uses_memcard,
            scripts,
            actions,
            controls,
            objects: objs,
            models,
            ttys: {
                let mut t = vec![];
                tty_specs(rdr, b"CONTROLS", &mut t);
                tty_specs(rdr, b"OBJECTS", &mut t);
                t
            },
        })
    }

    /// The menu's buttons (`m_buttons`: the controls in order).
    pub fn buttons(&self) -> &[Obj] {
        &self.controls
    }
}
