//! The engine's data layer, after the decomp's `src/gamez`: each module names the
//! decomp unit it follows, and does what that code does -- including where it can
//! fail, and how -- rather than what a format's shape suggests. Every function here
//! is held to the decomp's own over socom2-native-port's oracle (`tests/oracle.rs`).
//!
//! | module | the decomp's | oracle ops |
//! |---|---|---|
//! | [`crc`] | `zutil/util_crc.cpp` CRC32String | 1 |
//! | [`rdr`] | `zrdr/zrdr_file.cpp` CRdrFile::Create, `zrdr_main.cpp`'s finders | 2, 3, 4, 7 |
//! | [`zar`] | `zar/zar_main.cpp` CZAR::Open / ReadDirectory, `zar_key.cpp`, `zar_search.cpp` Fetch | 5, 6 |
//! | [`package`] | `zutil/util_main.cpp` CPackage | 8 |
//! | [`tex`] | `ztex/ztex_main.cpp` CTexture::Read, CTexPalette::Read (a draft) | 10, 11 |
//! | [`node`] | `znode/node_io.cpp` CModel::Create, CNode::Read; `vis_main.cpp` CVisual::Create; `int_main.cpp` CDI::Create | 12 |
//! | [`vis`] | `znode/vis_load.cpp` hookupVisuals, hookupMesh; `vis_main.cpp` CVisual::SetBuffer | 13 |
//! | [`world`] | `Apps/FTS/database.cpp` LoadWorld; `znode/node_saveload.cpp` CSaveLoad::Load and the library loaders; `node_assetlib.cpp`; `node_world.cpp`; the copies of `node_main.cpp` / `node_model.cpp` | 14 |
//! | [`grid`] | `znode/grid_main.cpp` gridAddNodeToGrids, ReadClutter, AddClutter; `grid_cell.cpp`; `grid_clutter.cpp` CClutterList::Add | 18 |
//! | [`chars`] | `zchar/char_type.cpp` CCharacterType::Open / Parse; `zseal/seal_cfg.cpp`'s body-part ids | 25 |
//! | [`motion`] | `zbody/bone_init.cpp`, `bone_archive.cpp`, `si_script.cpp`, `si_object.cpp`, `body.cpp`'s BodyAddAnim; `zseal/seal_anim.cpp`'s AnimPush/AnimPop | 26 |
//! | [`files`] | CFileIO::Open's lookup: the mounted package's files, or the disc's | (8) |

pub mod runlog;
pub mod animset;
pub mod chars;
pub mod crc;
pub mod files;
pub mod grid;
pub mod motion;
pub mod node;
pub mod package;
pub mod rdr;
pub mod tex;
pub mod texfx;
pub mod vis;
pub mod world;
pub mod zar;

/// `CWorld::GetVersion()`: the directory number a map's .zed is opened at (oracle op 9).
pub const WORLD_VERSION: i32 = 0x10001;
