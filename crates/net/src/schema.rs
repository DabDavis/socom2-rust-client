//! The networked object kinds DME syncs field by field (`NetRegisterStructure`), as the game registers them.
//!
//! Class index = registration order (`func_002B8660`, fts_remote.cpp:2496-2502): SealState, PersonaState, the
//! blather (`func_002C2B20`, fts_net_blather.cpp:88), GrenadeState, GameState, BombState, PlatformState -- every
//! record's `[net] struct` lines say the same. Field id = the `NetObjectField` call's order within the kind; each
//! field is `size * count` bytes on the wire (dme.c's `func_00623F30`), its type code the call's fourth argument.
//! SealState registers its weapons twice (fts_net_seal.cpp:535-536): 37 fields, the last two the same member.

/// `NetObjectField`'s type code (its fourth argument), by the sizes it is used with: 0 a signed byte, 1 an
/// unsigned byte, 2 a short, 3 an unsigned short, 4 an int, 5 an unsigned int, 6 a float, 13 three floats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub size: usize,
    pub ty: u8,
    pub count: usize,
}

impl Field {
    pub fn bytes(&self) -> usize {
        self.size * self.count
    }
}

pub struct Class {
    pub name: &'static str,
    /// `sizeof` the registered struct (the `[net] struct ... size` line).
    pub size: usize,
    pub fields: &'static [Field],
}

impl Class {
    /// A full update's field data: every field in order (dmemessage.c:1255).
    pub fn data_bytes(&self) -> usize {
        self.fields.iter().map(|f| f.bytes()).sum()
    }
}

const fn f(name: &'static str, size: usize, ty: u8, count: usize) -> Field {
    Field { name, size, ty, count }
}

/// fts_net_seal.cpp:499-536 (field names: docs/lan-lane-scope.md 1.4, TypeSealState's members).
pub const SEAL: &[Field] = &[
    f("x", 4, 6, 1),
    f("y", 4, 6, 1),
    f("z", 4, 6, 1),
    f("m_64 heading", 2, 2, 1),
    f("m_68", 2, 2, 1),
    f("m_6a", 2, 2, 1),
    f("m_6c", 2, 2, 1),
    f("m_6e", 2, 2, 1),
    f("m_70", 2, 2, 1),
    f("m_72", 2, 2, 1),
    f("m_7a", 1, 0, 1),
    f("m_7b", 1, 0, 1),
    f("m_7c", 1, 0, 1),
    f("m_7e", 1, 1, 1),
    f("m_7f", 1, 1, 1),
    f("m_80", 1, 1, 1),
    f("m_81", 1, 1, 1),
    f("m_82 health 0", 1, 1, 1),
    f("m_83 health 1", 1, 1, 1),
    f("m_84 health 2", 1, 1, 1),
    f("m_85 health 3", 1, 1, 1),
    f("m_86 health 4", 1, 1, 1),
    f("m_87 health 5", 1, 1, 1),
    f("m_88 net life", 1, 1, 1),
    f("m_76 last killer", 2, 3, 1),
    f("m_89 killing item", 1, 1, 1),
    f("m_8a fire mode", 1, 1, 1),
    f("m_66 item", 2, 3, 1),
    f("unit id", 2, 3, 1),
    f("m_c", 4, 5, 1),
    f("m_10 controller word", 4, 5, 1),
    f("m_7d", 1, 0, 1),
    f("m_8b shots", 1, 1, 1),
    f("character type", 2, 3, 1),
    f("m_14 name", 1, 1, 32),
    f("weapons", 1, 1, 48),
    f("weapons (again)", 1, 1, 48),
];

/// fts_net_persona.cpp:369's registration.
pub const PERSONA: &[Field] = &[
    f("m_team", 4, 5, 1),
    f("m_4", 4, 4, 1),
    f("m_8", 4, 4, 1),
    f("m_c", 2, 3, 1),
    f("m_name", 1, 1, 32),
    f("m_clan", 1, 1, 16),
    f("m_3e", 1, 0, 1),
    f("m_3f", 1, 1, 1),
    f("m_40", 1, 1, 1),
    f("m_41", 1, 1, 1),
    f("m_42", 1, 1, 1),
    f("m_43", 1, 0, 1),
];

/// fts_net_blather.cpp:87: one field, the whole 460 bytes.
pub const BLATHER: &[Field] = &[f("blather", 1, 1, 460)];

/// fts_net_grenade.cpp:145-148.
pub const GRENADE: &[Field] = &[f("pos", 12, 13, 1), f("vel", 12, 13, 1), f("state", 1, 1, 1), f("shooter", 2, 3, 1)];

/// fts_net_game.cpp's registration (GameState).
pub const GAME: &[Field] = &[
    f("m_0", 1, 1, 5),
    f("m_8", 4, 5, 1),
    f("m_c", 4, 5, 1),
    f("m_10", 4, 5, 1),
    f("m_18", 4, 5, 1),
    f("m_14", 2, 3, 1),
    f("m_16", 2, 3, 1),
    f("m_1c", 1, 1, 1),
    f("m_1d", 1, 1, 1),
    f("m_1e", 1, 1, 1),
    f("m_1f", 1, 1, 1),
    f("m_20", 1, 1, 1),
    f("m_21", 1, 1, 1),
    f("m_22", 1, 1, 32),
    f("m_42", 1, 1, 24),
];

/// fts_net_bomb.cpp:224-227.
pub const BOMB: &[Field] = &[f("pos", 12, 13, 1), f("state", 1, 1, 1), f("holder", 2, 3, 1), f("defuser", 2, 3, 1)];

/// fts_net_platform.cpp:180-185.
pub const PLATFORM: &[Field] =
    &[f("m_yaw", 4, 6, 1), f("m_pitch", 4, 6, 1), f("m_node", 4, 4, 1), f("m_c", 2, 3, 1), f("m_e", 2, 3, 1), f("m_ammo", 2, 3, 1)];

/// The classes by index (sizes: the records' `[net] struct` lines).
pub const CLASSES: &[Class] = &[
    Class { name: "SealState", size: 144, fields: SEAL },
    Class { name: "PersonaState", size: 76, fields: PERSONA },
    Class { name: "BlatherState", size: 460, fields: BLATHER },
    Class { name: "GrenadeState", size: 36, fields: GRENADE },
    Class { name: "GameState", size: 92, fields: GAME },
    Class { name: "BombState", size: 20, fields: BOMB },
    Class { name: "PlatformState", size: 28, fields: PLATFORM },
];

pub fn class(i: u8) -> Option<&'static Class> {
    CLASSES.get(i as usize)
}

/// A field's value read by its type code (the bytes stay what is sent).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    F32(f32),
    Vec3([f32; 3]),
    Bytes(Vec<u8>),
}

pub fn value(field: &Field, b: &[u8]) -> Value {
    let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    match (field.ty, field.size, field.count) {
        (0, 1, 1) => Value::I8(b[0] as i8),
        (1, 1, 1) => Value::U8(b[0]),
        (2, 2, 1) => Value::I16(i16::from_le_bytes([b[0], b[1]])),
        (3, 2, 1) => Value::U16(u16::from_le_bytes([b[0], b[1]])),
        (4, 4, 1) => Value::I32(w(0) as i32),
        (5, 4, 1) => Value::U32(w(0)),
        (6, 4, 1) => Value::F32(f32::from_bits(w(0))),
        (13, 12, 1) => Value::Vec3([f32::from_bits(w(0)), f32::from_bits(w(4)), f32::from_bits(w(8))]),
        _ => Value::Bytes(b.to_vec()),
    }
}
