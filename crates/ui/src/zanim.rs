//! The menu's scripts as the disc stores them: `RUN/UIZANIM.ZAR` read as `CZAnimMain::LoadZAR`
//! reads it (`zanim/zanim_zar.cpp`, `zanim_set.cpp` CZAnimSet::Load, `zanim_anim.cpp`
//! CZAnim::Load, `zanim_names.cpp`), each anim's sequence data walked into its sequences
//! (`_zsequence`, 0x1C bytes: the name index, the flags, the command pointer the loader patches,
//! the size, three timers) and their commands (`_zanim_cmd_hdr`: data_type:16, quad_align:1,
//! timeless:1, data_size:14 -- the bytes, header included, that `CmdNext` steps).
//!
//! A core command's type is its registration's place in `CZAnimMain::InitCommands` plus one
//! ([`CMD_NAMES`]): IF 0x02, WAIT 0x0F; ids from 0x3B are later registrations (other systems'),
//! and `ui::UI_COMMAND` is the ui set's: 0x101. A UI command
//! ([`UiCmd`], `C2DAnimCmdHdr`) names its verb and its argument by index into the anim's names
//! (`CZAnim::GetName(i)`: the set's name table through the anim's index table).

use gamez::files::Files;
use gamez::zar::{Key, Zar};

/// `InitCommands`' registrations in order: a command's type is its index here plus one.
pub const CMD_NAMES: [&str; 58] = [
    "QUAD_ALIGN",
    "IF",
    "ELSEIF",
    "ELSE",
    "ENDIF",
    "OBJECT_MAKE_WORLDCHILD",
    "NODE_ACTIVE",
    "NODE_RENDERED",
    "RANGE_TEST",
    "RANDOM_WEIGHT",
    "FAIL",
    "ANIM_HEALTH",
    "ANIM_LOD",
    "LOOP",
    "WAIT",
    "OBJECT_BLENDMODE",
    "OBJECT_ACTIVE_STATE",
    "OBJECT_TRANSLATE_STATE",
    "OBJECT_ROTATE_STATE",
    "OBJECT_AIM",
    "OBJECT_MOTION",
    "OBJECT_MOTION_FROM_TO",
    "WHEEL_MOTION",
    "SCROLL_MOTION",
    "OBJECT_OPACITY_FROM_TO",
    "OBJECT_MOTION_SI_SCRIPT",
    "PARTICLE_SOURCE",
    "CAMERA",
    "DESTRUCTION_SOURCE",
    "SOUND",
    "UPDATE_SHADOW_MAP_LIGHTING",
    "LIGHT",
    "BLUR3D",
    "IRIS_EFFECT",
    "SCALE_COLOR",
    "TRUE_COLOR_SCALE",
    "RIPPLE",
    "RIPPLE_NODE_GROUP",
    "WHILE",
    "END_WHILE",
    "FOR_CHILDREN",
    "END_FOR_CHILDREN",
    "EXPRESSION",
    "BREAK",
    "CALL_ANIMATION",
    "STOP_ANIMATION",
    "PAUSE_ANIMATION",
    "RESUME_ANIMATION",
    "INVALIDATE_ANIMATION",
    "CALL_SEQUENCE",
    "STOP_SEQUENCE",
    "DEBUG",
    "OBJECT_ADD_CHILD",
    "OBJECT_DELETE_CHILD",
    "MESSAGE",
    "TIMER",
    "FIRE_WEAPON",
    "REMOVE_SATCHELS",
];

/// `ui::UI_COMMAND`'s type: `AddCmd` splits a name at `::` into a command set (`GetCmdSet`) and
/// a command, the id the set in the high byte and the place in the low (each set's first place
/// taken before its first registration, as the core set's: UI_COMMAND the ui set's 1).
pub const UI_COMMAND: u16 = 0x101;
/// `ui::UI_APP_COMMAND`'s.
pub const UI_APP_COMMAND: u16 = 0x102;

/// A command's registered name (`None`: another system's, or none).
pub fn cmd_name(ty: u16) -> Option<&'static str> {
    (ty as usize).checked_sub(1).and_then(|i| CMD_NAMES.get(i)).copied()
}

/// A command record: its header's fields and its bytes (header included).
#[derive(Clone, Debug, PartialEq)]
pub struct Cmd {
    pub ty: u16,
    pub quad_align: bool,
    pub timeless: bool,
    pub data: Vec<u8>,
}

/// A UI command (`C2DAnimCmdHdr`): the node reference at 4, the verb's name index at 6, the
/// argument's at 8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiCmd {
    pub node_ref: u16,
    pub command: u8,
    pub argument: u16,
}

impl Cmd {
    pub fn ui(&self) -> Option<UiCmd> {
        if self.ty != UI_COMMAND || self.data.len() < 10 {
            return None;
        }
        let h = |o: usize| u16::from_le_bytes([self.data[o], self.data[o + 1]]);
        Some(UiCmd {
            node_ref: h(4),
            command: self.data[6],
            argument: h(8),
        })
    }
}

impl Cmd {
    /// The UI commands a command carries inside it (an IF's or a WHILE's condition is an
    /// EXPRESSION whose operands are commands of their own): each 4-aligned header word of type
    /// UI_COMMAND whose record fits.
    pub fn nested_ui(&self) -> Vec<UiCmd> {
        let mut out = vec![];
        let mut o = 4;
        while o + 10 <= self.data.len() {
            let h = u32::from_le_bytes(self.data[o..o + 4].try_into().unwrap());
            let n = (h >> 18) as usize;
            if h as u16 == UI_COMMAND && n >= 10 && o + n <= self.data.len() {
                let c = Cmd {
                    ty: UI_COMMAND,
                    quad_align: false,
                    timeless: false,
                    data: self.data[o..o + n].to_vec(),
                };
                out.extend(c.ui());
            }
            o += 4;
        }
        out
    }
}

/// A `_zsequence` with its commands.
#[derive(Clone, Debug, PartialEq)]
pub struct Seq {
    pub name_index: u16,
    /// The flags word at 4 (activation, state, ...).
    pub flags: u32,
    pub cmds: Vec<Cmd>,
}

/// A `CZAnim` as Load reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    /// `Anim_Params`' bytes (`_zanim_anim_params`).
    pub params: Vec<u8>,
    /// `Name_Index_Table`: indices into the set's names.
    pub name_index: Vec<u16>,
    pub seq_data: Vec<u8>,
    pub seqs: Vec<Seq>,
    /// `Node_Ref_List`: each `_zanim_node_ref`'s bit word (its node pointer, the second word, is
    /// cleared at load).
    pub node_refs: Vec<u32>,
    /// (lane n37) `Anim_Health`'s bytes (`CZAnimHealth`, 0x18: the health node's index first), when the anim has the key.
    pub health: Option<Vec<u8>>,
}

/// A `CZAnimSet`: its names and anims.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub name: Vec<u8>,
    pub names: Vec<Vec<u8>>,
    pub anims: Vec<Anim>,
    /// `CZAnimSet::LoadSIScript`: the set's SoftImage scripts, in key order.
    pub si_scripts: Vec<SiScript>,
}

/// A `_zanim_si_script` (zanim.h: `Script_Params`, 0x18 bytes, and its `Script_Data`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SiScript {
    /// `Script_Params` as stored (the data pointer at 0x14 is the archive's, replaced at load).
    pub params: Vec<u8>,
    /// `spline_interp`: the word at 0x4's bit 0 (MW and the host both allocate a bit-field from
    /// the low bit on a little-endian target).
    pub spline: bool,
    /// `script_data_size` (0x10).
    pub size: i32,
    /// `Script_Data`: `size` bytes when positive, else none (`script_data` 0).
    pub data: Vec<u8>,
}

impl Set {
    /// `CZAnim::GetName(i)`.
    pub fn name<'a>(&'a self, a: &Anim, i: usize) -> Option<&'a [u8]> {
        let k = *a.name_index.get(i)? as usize;
        self.names.get(k).map(Vec::as_slice)
    }

    /// `CZAnim::GetName()`: the anim's own (`m_name_index`, the params' first byte).
    pub fn anim_name<'a>(&'a self, a: &Anim) -> Option<&'a [u8]> {
        self.name(a, *a.params.first()? as usize)
    }

    /// The anim of that name (`GetAnim(name)` within the set; names compared ignoring case).
    pub fn anim(&self, name: &[u8]) -> Option<&Anim> {
        self.anims
            .iter()
            .find(|a| self.anim_name(a).is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }
}

/// A sequence data buffer walked: the sequences tiling it by their size, the commands tiling each
/// from 0x1C. `None` where either does not tile (the game would run off; the disc never does).
pub fn sequences(data: &[u8]) -> Option<Vec<Seq>> {
    let w = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let mut out = vec![];
    let mut at = 0;
    while at + 0x1C <= data.len() {
        let size = w(at + 0xC) as usize;
        if size < 0x1C || at + size > data.len() {
            return None;
        }
        let mut cmds = vec![];
        let mut c = at + 0x1C;
        while c + 4 <= at + size {
            let h = w(c);
            let n = (h >> 18) as usize;
            if n < 4 || c + n > at + size {
                return None;
            }
            cmds.push(Cmd {
                ty: h as u16,
                quad_align: h & 1 << 16 != 0,
                timeless: h & 1 << 17 != 0,
                data: data[c..c + n].to_vec(),
            });
            c += n;
        }
        if c != at + size {
            return None;
        }
        out.push(Seq {
            name_index: w(at) as u16,
            flags: w(at + 4),
            cmds,
        });
        at += size;
    }
    (at == data.len()).then_some(out)
}

fn fetch<'a>(z: &'a Zar, k: &Key, name: &[u8]) -> Option<&'a [u8]> {
    z.fetch(k.find(name)?)
}

fn count(z: &Zar, k: &Key, name: &[u8]) -> i32 {
    fetch(z, k, name)
        .and_then(|b| b.get(..4))
        .map_or(0, |b| i32::from_le_bytes(b.try_into().unwrap()))
}

/// `CZAnimNameTable::Load`: the table's keys' names, in order (none unless the count is positive).
fn name_table(z: &Zar, k: &Key) -> Vec<Vec<u8>> {
    if count(z, k, b"Name_Table_Count") <= 0 {
        return vec![];
    }
    k.find(b"Name_Table")
        .map(|t| t.children.iter().filter(|c| c.size != -1).filter_map(|c| c.name.clone()).collect())
        .unwrap_or_default()
}

/// The menu's ZAR (`ZAnim.OpenZAR("run/uizanim.zar")`, version 72): every set.
pub fn load(files: &mut Files, path: &str) -> Option<Vec<Set>> {
    let z = Zar::open(&files.open(path)?, 0, 1)?;
    let main = fetch(&z, &z.root, b"Anim_Main_Params")?;
    if main.len() < 4 {
        return None;
    }
    let mut sets = vec![];
    for s in &z.root.find(b"Anim_Sets")?.children {
        if s.size == -1 {
            continue;
        }
        let names = name_table(&z, s);
        // CZAnimSet::LoadSIScript (before the anims, as Load calls it)
        let mut si_scripts = vec![];
        if let Some(list) = s.find(b"SoftImage_Script_List") {
            for k in list.children.iter().filter(|c| c.size != -1) {
                let mut params = fetch(&z, k, b"Script_Params").unwrap_or_default().to_vec();
                params.resize(0x18, 0);
                let w = |o: usize| i32::from_le_bytes(params[o..o + 4].try_into().unwrap());
                let size = w(0x10);
                let data = if size > 0 {
                    let mut d = fetch(&z, k, b"Script_Data").unwrap_or_default().to_vec();
                    d.resize(size as usize, 0);
                    d
                } else {
                    vec![]
                };
                si_scripts.push(SiScript {
                    spline: w(4) & 1 != 0,
                    size,
                    data,
                    params,
                });
            }
        }
        let mut anims = vec![];
        if let Some(list) = s.find(b"Animation_List") {
            for a in list.children.iter().filter(|c| c.size != -1) {
                let params = fetch(&z, a, b"Anim_Params").unwrap_or_default().to_vec();
                let n = count(&z, a, b"Name_Index_Table_Count");
                let name_index = if n > 0 {
                    fetch(&z, a, b"Name_Index_Table")
                        .unwrap_or_default()
                        .chunks_exact(2)
                        .take(n as usize)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect()
                } else {
                    vec![]
                };
                let size = count(&z, a, b"Seq_Data_Size");
                let seq_data = if size > 0 {
                    fetch(&z, a, b"Seq_Data").unwrap_or_default().to_vec()
                } else {
                    vec![]
                };
                let seqs = sequences(&seq_data)?;
                let nr = count(&z, a, b"Node_Ref_Count");
                let node_refs = if nr > 0 {
                    fetch(&z, a, b"Node_Ref_List")
                        .unwrap_or_default()
                        .chunks_exact(8)
                        .take(nr as usize)
                        .map(|c| u32::from_le_bytes(c[..4].try_into().unwrap()))
                        .collect()
                } else {
                    vec![]
                };
                let health = fetch(&z, a, b"Anim_Health").map(<[u8]>::to_vec);
                anims.push(Anim {
                    params,
                    name_index,
                    seq_data,
                    seqs,
                    node_refs,
                    health,
                });
            }
        }
        sets.push(Set {
            name: s.name.clone().unwrap_or_default(),
            names,
            anims,
            si_scripts,
        });
    }
    Some(sets)
}
