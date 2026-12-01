//! The game's front end, after the decomp's `zui/`, `ztwod/` and the menu's ZAnim: what it reads
//! and the 2D packets it builds, each module held to socom2-native-port's oracle (`tests/oracle.rs`).
//!
//! | module | the decomp's | oracle ops |
//! |---|---|---|
//! | [`loc`] | `zutil/util_loc.cpp` CStringTables, CLocTable | 21 |
//! | [`font`] | `ztwod/c2dfont.cpp` C2DFont::Load, LoadChar, GetGlyph | 22 |
//! | [`design`] | `zui/zui_spec.cpp` CGameDlgDesign::LoadFromRdr, the specs; `zui.cpp` ParseButtonAnim | 24 |
//! | [`string`] | `ztwod/c2dstring.cpp` C2DString: Load, the layout cursor, MakePacket's writer | 23 |
//! | [`exec`] | `zanim/` CZAnimMain, CZAnim, the core commands; `zvalve/` VALVE; `zsys_sched.cpp` | the port's `PLAT_ZANIM_TRACE=4` record |
//! | [`menu`] | `zui/zui.cpp` CGameMenu's nodes (LoadFromDesign, Add2dNode); `zrndr_pipe.cpp` RenderUiNodeRecursive; `zui_2d.cpp` C2DVisual::Render, CRenderableString::Draw | the port's recorded front end |

pub mod assets;
pub mod bitmap;
pub mod design;
pub mod draw;
pub mod equip;
pub mod exec;
pub mod fe;
pub mod hud;
pub mod lan;
pub mod listbox;
pub mod font;
pub mod loc;
pub mod menu;
pub mod netclock;
pub mod popup;
pub mod replay;
pub mod sound;
pub mod sound_rec;
pub mod string;
pub mod tty;
pub mod uivar;
pub mod zanim;
