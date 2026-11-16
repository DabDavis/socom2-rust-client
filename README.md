# socom2-rust-client: a SOCOM II client in Rust

A native client for *SOCOM II: U.S. Navy SEALs* (PS2, SCUS-97275) that owns its own data
structures, rather than running the PS2 program the way socom2-native-port (the matching decomp
compiled for the host) does. The model is eqoa-rust-client-vanilla, EQOA's: every piece is written
from the decomp's source and **held to the port's oracle** -- the game's own executable answering
requests with the decomp's functions over a pipe -- value for value, disc-wide.

**No game data is in this repository**, and none is downloaded: you need your own disc image
(`run/socom.iso`, or `$SOCOM_ISO`).

## The plan

1. **The data layer** (`gamez`), the oracle's ops one by one, each test reading the whole disc;
   textures and palettes (ops 10, 11) as the map loaders read them.
2. **The world**: models (12), visuals and meshes (13), and a map's libraries, world tree and
   landmarks (14) done.
3. **The renderer**, the game's own path: the engine builds each visual's DMA/VIF packets
   (`vis_vu.cpp`, `CVisual::VuUpdate`: the object header, the VU program, the buffers the hookup
   set), VU1 runs **the game's microcode** on them and XGKICKs GIF packets, the GS draws. Here:
   - `vu`: a VIF1 + VU1 micro-mode interpreter (the port's `vu_core.inc` model: EQOA's vusim,
     bit-exact with PCSX2): **agrees** bit for bit with the port's on all 140,000 recorded
     launches (front end and M51) and on the VIF-level replay of the whole stream;
   - `gs` + `render`: the GIF stream into the GS's state, local memory, CLUTs and primitives,
     drawn with wgpu, held to the port's software GS on recorded fields (memory exactly, frames
     by image);
   - `pkt`: the packet builders (`CVisual::VuUpdate`: `VuObjectSetup`, `VuBatchProgram`, the
     detail and specular passes, the lights' packet) under the pipe's walk and the camera's
     `Update`, in a modelled scratchpad: **agrees** with oracle op 15 byte for byte on all 34
     maps, and through `vu` (the game's microcode) XGKICK for XGKICK with the port's VU1;
   - the microcode at run time: the overlays decrypted off the player's disc by the disc's own
     DNAS code (as eqoa-rust-client-vanilla's `dnas` crate does EQOA's), none of it in this
     repository -- **done** (`overlay`: ~1.02 billion instructions interpreted, ~11 s release,
     then instant from the cache).
   - **the first standalone frame** (`client`): VU1 started from the disc's own microcode chains
     (zRndrInit), the frame's packets through this side's VIF1/VU1 into `gs` and `render`, zVid's
     GS environment and RenderWorld's texture commands (`texmgr`) around them -- no oracle at run
     time; and a map viewer (`viewer`).
4. **The front end** (`ui`), held the same way: the data it reads (the string tables, the fonts, the
   dialogs' designs) and the 2D packets it builds, op by op; the whole screens against the port's
   own run on a scripted pad (its GS recorded over a window per screen). Done: the data and the
   string packets, the images and the menu's texture relocator, the node tree and its walk
   (`ui::menu`: LoadFromDesign's Add2dNode, RenderUiNodeRecursive, C2DVisual::Render), the
   buttons' 2D part and the focus, the menu's scripts decoded (`ui::zanim`) and RUN
   (`ui::exec`: CZAnimMain, CZAnim, the scheduler, the core commands, VALVE, UI_COMMAND through
   UICommandTable; `ui::fe`: CGameMenu::Tick, HandlePad, SwitchMenu's fade, the menu stack, the
   pop-up, the handlers the path reaches), held to the port's per-frame record of every command;
   the buttons' ticked looks; and the whole frame DRAWN by this side (`ui::draw`, `client::front`:
   CMenuState::Tick's backplane through the relocator, the ui world's RenderWorld with the main
   menu's 3D roller turned by the scripts, the foreplane, the swap) -- GS memory byte for byte with
   the port's recorded fields on every recorded screen (the intro's memory-card pop-up, the main
   menu, Select Rank, both controller screens and their YES/NO pop-up, the briefing's teletypes and
   its mission picture named through a UI variable); the viewer's front-end mode (keyboard,
   gamepad, DEPLOY into the map).
5. **Characters** (ops 25, 26): a SEAL or an AI made and posed as the game does (`chars`,
   `motion`), in its creation pose (`animset`), and drawn: RenderWorld's character pass (`pkt`'s
   RenderMesh, the palette as DMA refs, the character sets' own buffers, the delayed gear and eyes)
   held to op 17, its pictures to op 19, the viewer spawning and animating SEALs, a player's SEAL
   with its shadow (the shadow pass, the light lists, the shadow-map passes) -- done. Open: the AI
   and movement.
6. Then input, the simulation, sound, LAN play.

## Crates

| crate | what | held to |
|---|---|---|
| `iso` | ISO 9660 reader (eqoa-rust-client-vanilla's) | the disc |
| `gamez` | the engine's data layer: `grid` the world's grid (each cell's atoms as gridAddNodeToGrids linked them, ReadClutter's props and both clutter lists), `crc` CRC32String, `rdr` CRdrFile::Create and the zrdr finders, `zar` CZAR::Open/Fetch/FetchLIP, `package` CPackage, `files` CFileIO::Open's lookup, `tex` CTexture::Read and CTexPalette::Read, `node` CModel::Create's scene graph, `vis` hookupVisuals / hookupMesh / SetBuffer, `world` LoadWorld, `chars` character.rdr's types and a SEAL made as ftsCreateSeal makes one (the mesh cloned, its LODs, the parts, the gear, `mesh_textures` FindMeshTextures), `motion` the motion scripts and a pose (func_00577DF0, OrientParts, BuildMatrixPalette), `animset` animset.rdr's sets (AnimSet::Load, Inherit, GetScript, the archives' Register) and the creation pose (func_0058C600's BindAnimSet) | oracle ops 1-14, 18, 25, 26 |
| `overlay` | the engine's two overlays (OVL1 `ftscore` at 0x1E7000, OVL2 `zsealetc` at 0x4C5380: all the engine's code, its VU1 microcode among it) decrypted off the player's disc by running the disc's own boot -- MAIN's crt0, `sceCdInit`, the loader's disc path (`0x1C59C0`), DNAS.BIN self-decrypting as it runs, MAIN's own inflate -- in an EE interpreter (eqoa-rust-client-vanilla's `dnas` CPU); syscalls, SIF RPC and the IOP's file server answered in HLE. `overlay::overlays(&mut iso)`; kept in the platform cache dir (`$SOCOM_CACHE`) | the decomp's `extracted/overlays/` (`decrypt_overlays.py`), byte for byte, and the r0001 digests |
| `oracle` | the client side of the port's `build/oracle` (tests only) | -- |
| `pkt` | a frame's per-visual VU packets: `vu0` the VU0 macro helpers (zmath_matrix, fov, the port's libvu0), `camera` CCamera's defaults / Load / Update / TestFOV / TestFOG, `spr` the scratchpad's packet ring and `CSPR::Kick`/`Copy`/`zSysFifoKick`, `frame` RenderAtom/RenderNode/RenderVisual/CAlpha::Render with NodeSetup, BuildNodeLocalLightList over the grid's lights, 0x3B6B20, VuUpdate and its builders, `vif` the kicks walked into the VIF1 stream; `frame::walk` `CPipe::RenderWorld` whole (`Frame::render_world`: the prelude's FOGCOL, z-write and texture-command packets, the grid's ordered walk over the frustum's hull, `RenderCell` and the clutter, `RenderAtom`/`PrepareAtom`, the mid plane, the landmarks, `CAlpha::Insert`'s depth order, the alpha buffer's frame list); `frame::chars` the characters (`RenderMesh`, `SaveDelayedNode`/`RenderDelayedNodes`, the sets' `TestFOV`, a clone's chain with its palette refs) | oracle ops 15, 17 |
| `vu` | VU1 micro mode and VIF1, interpreted (the port's `vu_core.inc`, `vu1.c`, `vif.c`): the game's own VU1 microcode run as the port runs it -- the timing model, round-toward-zero/FTZ/DAZ floats (in software, `float`; and on the host's SSE unit under the port's MXCSR for a run, `float::hw`: what `run` uses), planned blocks as Mops, XGKICK's packets; MPG, UNPACK, DIRECT, MSCAL/MSCNT | the port's recorded launches (`PLAT_VU1_RECORD`) |
| `gs` | the Graphics Synthesizer on the CPU: `Gs::gif_feed` (gif.c's PACKED with A+D, REGLIST, IMAGE, PRE), the registers, 4 MiB of local memory with every PSM's swizzle (`mem`), host->local / local->local / local->host transfers, the CLUT load (CLD, CSM1 with the 8-bit swizzle, CSM2, CSA), texture decode (`tex`, TEXA), the vertex queue's kicks into `Draw`s with their resolved state, gs.c's rasteriser as the reference (`soft`), recordings (`record`) and the display read-out (`display`); a whole host->local transfer skipped when its blocks already hold what it writes (`skip_transfers`: the world's textures are sent every frame) | the port's gs.c, on fields recorded from the port (`PLAT_GS_RECORD`) |
| `texmgr` | the texture manager (`ztex_manager.cpp`): the GS texture buffers a world's load sets up (`doSetupBuffers`, the default and shadow buffers, LoadWorld's walk of the libraries by render phase with each Hookup, the light/specular maps, `CPipe::Flush`), `Load(false)` (MakeChain / RelocateAll), `UpdateTextureSelects`, `Hookup`, the load chains as DMA tags with symbolic refs and as the GIF quadwords PATH3 gets (`TexManager::gif`, ready for `gs::Gs::gif_feed(3, ..)`), a texture's select with its relocated TEX0/MIPTBP (`TexManager::select`); a frame's alpha buffer (`dyn_list`, `with_mip_levels`, `set_dyn_list`, `add_dyn_tex`, `add_tex_list`); the character sets (`add_texture_asset_character`: AddTextureAssetCharacter, TexListHolds, AddMipLevels by phase, a set's own buffer) | oracle ops 16, 17, 25 |
| `render` | the GS's draws on the GPU (wgpu 30, offscreen): `GpuGs` on the `Gs` kick hook, a buffer per FRAME/ZBUF region at the frame buffer's resolution, written back into GS memory when the game reads it; `gs.wgsl` is gs.c's pixel pipeline with the blend as dual-source blending; `drawn_color` for a presenter that shows the displayed buffer in place | the port's frames and gs.c's memory |
| `client` | the frame pipeline as a library: `front` the front end's frame (CMenuState::Init's texture state, LoadFromDesign's libraries, PrepModels into the ui world, `m_doUI`, GetLandmarkFarPlane; CMenuState::Tick's drawing around `Pipeline::render_world`); `vu1init` (zRndrInit: VU1's 0xCD fill, `vu1_DataSegment1` 0x3DBFE0 and `vu1_CodeSegment1` 0x3D8270 walked as DMA source chains out of the OVL1 image into VIF1), `zvid` (initcode, the frame restore and its clear sprite, FOGCOL and the clear colour from the camera's fog, zVid_Swap's DISPFB/DISPLAY2/PMODE -- the packets read out of the image and patched where zvid_init.cpp patches them), `pipeline` (a world's frame: pkt -> the VIF1 stream with its pointers made concrete -> VU1 -> XGKICKs -> `gs::Gs`; RenderWorld's FIFO texture commands at their places; `TextureSource` the seam), `textures` (`texmgr` behind it), `camera`; `Pipeline::world_frame` RenderWorld's whole frame, each FIFO command acted on at its marker; `set_threaded`: the GS (and its kick hook, the GPU back end) on a thread of its own a frame behind the packets (`settle`, `after_gs`); `seals` SEALs made, posed and given their texture sets for the frame (`Pipeline::chars`: the in-view bits, palettes and levels a frame leaves) | op 15 flag 4's VU1/VIF1 snapshot and XGKICKs; op 17 flag 4's XGKICKs |
| `ui` | the front end: `draw` the 2D frame's walks as the GS gets them (RenderUiNode through `g_relocDblBuf`: each texture's load at once on PATH3, each kick's DMA chain as VIF1 words), `uivar` CUIVarManager / Format, `bitmap` C2DBitmap (Load, SetTrans, MakePacket) and CDblBufTextureRelocator (Init, PreGetSprPacket over `texmgr`), `loc` CStringTables / CLocTable::Read (`RUN/LOCALE/<lang>/<name>LOC.zar`), `font` C2DFont::Load / LoadChar / GetGlyph over fonts.rdr, `string` C2DString::Load, UpdatePos, GetCharWidth and MakePacket's cursor and packet writer (built in `pkt::spr`'s scratchpad, its history included), `design` CGameDlgDesign::LoadFromRdr (libraries, font, background, ParseButtonAnim's actions, the controls and objects by type, models), `assets` FindRdr's reader archives and GetTexHandle's libraries, `menu` CGameMenu's node tree (LoadFromDesign / Add2dNode, FindChild, the focus: MakeNext/Prev/ButtonActive) and the draw walk (RenderUiNodeRecursive's matrices and opacity stack, C2DVisual::Render, CRenderableString / C2DBitmap / C3StateButton Draw), `zanim` RUN/UIZANIM.ZAR as LoadZAR reads it (sets, names, anims, sequences, commands, the UI commands); `examples/fe_frames.rs` the port's recorded front end through `gs`, side by side, with a probe for this side's string packets in the recorded fields | oracle ops 21-24, 27; the port's recorded front end (`fe_frames`, `fe_zanim`) |
| `sim` | the mission's simulation (the per-frame tick after DEPLOY). Lane S1: `record` the port's `[sim]` record parsed (socom-port `tools/sim_record.sh`); `pad` CPad::Tick's sticks; `ctrl` the controller layouts, ThrottlesPreTick, TickAimPitch at rest; `replay` both run free over a record. Lane S2: `body` PreTick's throttle cuts, Tick's turn cut, `CQuat` (Exp, Mul, Normalize; Apply as the game's own VU0 program at 0x50 on the `vu` interpreter), ComputeNextPosition's turn, GetVelocity over the top blend's anims (`CZSIObject::GetVelRaw`, motion.rdr's playback into `m_10`) with Tick_0's quadrant hold and the crawl's dpos, f44; `stance` the stance button's pressure into m_desiredState; `mreplay` all of it against the record. Lane S3: `collide` the world's collision (grid_main.cpp's traversal, grid_di.cpp's GetIntersect / GetAltitude / GetIntersectBatch and their node walks, the cells' DI clutter, TestMask's regions, BatchMarked's every-set search; each polygon on the game's VU0 programs 0x70/0x10/0x20/0x80), `material` (materials.rdr's SOILS, the world's DefaultMaterial), `step` (ComputeNextPosition's tail: the push, HandleSliding and its slide with SealGetAltitude, the steep ground's edge points, the held ground's push; PrePostTick's func_005483D0: the delayed probes' walls, the slide along them, the probes ahead; the height; PostTick's ground answer func_005B0420 with func_0059AD30's ground probe; Tick's gate: the controllers' switch). Lane S4: `blend` (the body's blend stack -- ACTIVE_ANIM, CZBodyAnimBlend's Reset/Propagate/Synch/GetVelocity, CBody::PushBlend/PopBlend -- any SEAL's, the AI lane's too), `machine` (the blend machine: UpdateStance with func_00552EC0's tests, Stand/Crouch/Prone and their pushes, func_00588BC0, CZSealBody::PopBlend, ClearStack, ClearToBase, CheckAnim, CanInterrupt, SealAnim, InStateStand/Crouch/Prone, StandStill, StandTurning, MoveControl, CrouchMoveControl, MixAnims, TurnControl, ProneControl, UpdateQuadrant, SmoothXZThrottles, IsStopped; Tick_0's velocity, the turn in place's root travel, ComputeNextPosition's crawl and height drop; the world asked through `machine::Env`), `mrun` (it against the record's `k<phase>` lines, free or resynced; OKToStand's and func_0054D620's rays the record's, their hits this side's). Not written: PostPreTick's 31 probe rays (off the posed skeleton: the record's rays, this side's hits), the player's wall step in ComputeNextPosition (func_00549F30/00549C30: not met yet), a ladder's step, the prone's ground push, m_1120, the foot pinned through a turn in place (func_0054EA80: PartInSpace off the posed skeleton -- move1's 64 frames, counted and the record's step taken) | the port's mission records (`tests/sim_record.rs`, `tests/body_record.rs`, `tests/collide_record.rs`, `tests/step_record.rs`) |
| `viewer` | the front end (no map named: from the boot screen, `fe.rs`; `--fe-script` headless PNGs, and at DEPLOY the mission's map and its first frames: with `SOCOM_MSTART_REC` (the port's run.log of the same pad, `ZANIM_TRACE=4`: its `[ms]` lines) the mission's camera and LoadVehicles' SEALs from the port's first mission frame (`mission.rs`: the camera is the first tick's CAppCamera, the poses the first tick's -- the simulation's, taken from the record; the SEALs made here, the first the player's with its shadow), else the map's default camera; DEPLOY loads the mission's map; a gamepad by evdev, `pad.rs`) and a map viewer: winit + wgpu presenting the displayed buffer (from the GS thread), free-fly camera, map picker, SEALs spawned and animated (`chars.rs`); `--shot cam.json out.png` (`--seq N`: N frames, each PNG and GS memory's hash), `--bench N` headless (`--nosync --cam cam.json`: the window's path); `tools/identity.sh` the cross-build identity check | (eyes: screenshots) |

## Status

| oracle op | what | state |
|---|---|---|
| 1 crc32 | CRC32String | **agrees**: 2,003 strings |
| 2, 7 rdr, zar_rdr | CRdrFile::Create / Load | **agrees**: all 179 .rdr files in the disc's 20 .ZARs, tree for tree (flags, counts, the `nofree` aliases) |
| 3 rdr_find | zrdr_findtag | **agrees**: 5,969 tags (a tag last in its array is reported as past the end: the game reads the next packed slot, which nothing can compare) |
| 4 rdr_get | findint/real/uint/bool/STRING/PNT3D | **agrees**: 6,976 finds |
| 5, 6 zar, zar_fetch | CZAR::Open, the key tree, Fetch | **agrees**: 20 .ZARs and 1,809 .zeds, every tree, 23,384 keys' bytes |
| 8 package | CPackage::Open's directory | **agrees**: all 34 map .ZDBs |
| 9 consts | CWorld::GetVersion | 0x10001 |
| 10 texture | CTexture::Read: TEXTURE_PARAMS, format, palette id, GS words, TEX0/MIPTBP1/2 out of the GIF select, the pixels, the select | **agrees**: all 16,578 textures in every .zed on the disc and in the 34 packages (111 with mip levels) |
| 11 palette | CTexPalette::Read: PALETTE_PARAMS, the id, the CLUT | **agrees**: all 14,846 palettes |
| 12 model | CModel::Create: every node's params (the bits AddVisual / AddDI / AddChild turn on), region mask, visuals, DIs, children | **agrees**: all 5,628 models -- 44,141 nodes (194 lights), 36,129 visuals, 279,018 DIs |
| 13 visuals | hookupVisuals / hookupMesh out of each library's `_MDL.ZED` (and `WORL_MDL.ZED`): node numbering, the key fallback, dropped visuals, every view's head as SetBuffer edits it | **agrees**: 230 GEOs, 5,556 models (560 meshes), 20,578 visuals' buffers, head for head |
| 14 world | LoadWorld after the engine's start-up: the libraries (root, autoload, render phase, textures, palettes), every model's tree with its instances (CNode::_Copy / CreateInstance) and their views, each model's `m_list` (name, view, parent), the world's tree (cells, lights, world_tree, the world model's children), the landmarks | **agrees**: 34 maps, 456 libraries, 5,530 models (7,194 instances listed, 64,799 views' heads), 35,216 world nodes (6,421 instances), 115 landmarks |
| 15 render | a frame of a loaded world from a camera: the camera's Update and block, each atom through the pipe's walk (FOV verdict and clip word, fog, LOD, detail range, alpha), the lights' packet (with the grid's local lights) and every VuUpdate's kicks, the alpha pass; the VIF1 stream they make; with flag 4 the port's XGKICKs of it | **agrees**: 34 maps x 3 cameras, each frame whole and atom by atom -- 27,213 frames, 75,240 visuals and 8,826 translucent, 251,075 kicks (3.8 M quadwords), 381 MB of VIF1 stream, nothing refused; through VU1 1.32 M XGKICKs (11.9 M quadwords). Not compared: the specular frame's 16 words a visual (`func_00307700` crosses with stack leftovers: 37,192 words), VU1 past the first of them (72 frames). Negative controls (the camera moved 0.01, the scratchpad's history forgotten, the clip register's history, the camera block 0.1% off through VU1) each make frames differ |
| 17 world_frame | `CPipe::RenderWorld` itself for a camera: every kick in order, the walk traced (each atom, node, cell, clutter prop and visual at the kick it starts at), the texture commands by buffer, each load's chain | **agrees**: 34 maps x 3 cameras, every kick byte for byte -- 102 frames, 20,747 kicks (309,402 quadwords), 28 MB of VIF1 stream, 43,097 trace entries, 3,560 cells and 4,383 clutter entries drawn, 510 texture commands; nothing refused, no word unknown (VuSpecularSetup's frame computed since the port zeroes `func_00307700`'s unset lanes). The texture commands' chains (texmgr): 306 of 306 equal, the alpha buffer's frame list on all 102. Through VU1 (`client::world_frame`): 376,860 XGKICKs (2.9 M quadwords) equal; pointer words only in GIF tag word 3 of NREG <= 8 tags (25,326). Negative controls: the camera 0.01 along x and a cell over each make all 102 frames differ; the 0.01 move changes the XGKICKs on 30 of 34 maps (the other four draw nothing from that camera) |
| 25 character | a character type's SEAL or AI made in a loaded world as CMission::LoadVehicle makes one (`ftsCreateSeal`, `TeleportTo`): the type (character.rdr through CCharacterType::Open, bases and gear), the node tree with every node's params, the cloned mesh's levels (heads made symbolic again), the sub-meshes, the body parts' ids, nodes, parents and live bits, the aux parts (gear, eyes) | **agrees** (`gamez/tests/chars.rs`, `CHARS_MAPS=all`): 34 maps, 15,912 types listed (1,394 held by their worlds), every held type made -- 1,394 SEALs (the first a player's, with its camera node), 55,860 nodes params for params |
| 26 pose | the SEAL posed by one motion script at a fraction (the blender's AnimPush with the raw readers -- lerp and slerp --, AnimPop, OrientParts), the scripts listed, BuildMatrixPalette | **agrees** on what is known, 34 maps, each SEAL posed at two times of a script picked through the list: 12,200 scripts listed (names, frames, loops), 62,538 moved parts (position, quaternion), 104,558 node matrices and 58,546 palette matrices bit for bit (with the creation pose below: 111,720 node and 72,488 palette matrices, none unknown). Negative controls: the nearest-frame readers, and positions taken from the wrong slots, each differed on every SEAL of M51/MP1 (the first writing); the later time moved 1,379 of 1,394 palettes |
| 26, creation pose | a made SEAL's parts as func_0058C600's bind leaves them (animset.rdr's first set for the type, Stand for the rifle, its script at frame 0) against op 26 with no script; OrientParts' nodes and BuildMatrixPalette's palette | **agrees** (`gamez/tests/chars.rs` `creation_pose`, `CHARS_MAPS=all`): 1,394 SEALs on 34 maps, none refused -- 34,850 parts, 55,826 node and 36,244 palette matrices bit for bit; not known: 4,182 item slots with no node (rifle, pistol, weapon: never drawn). With it op 26's poses leave nothing unknown (111,720 node and 72,488 palette matrices equal). Negative control: the script's second frame differs on all 1,394 |
| 17 with SEALs | RenderWorld with SEALs (AIs) placed in view: the walk marking them in view (`m_drawCharacters` off), the sets' TestFOV, each set's own buffer set up and loaded, RenderMesh (palette, SetLOD, the clone's chain), the delayed gear and eyes under the common buffer | **agrees** (`pkt/tests/chars.rs`, `CHARS_MAPS=all`): 34 maps x 3 views, 136 SEALs (several types a map, the first in its creation pose, the rest posed by scripts), 102 frames, 41,131 kicks (800,844 quadwords), 97 MB of VIF1 stream with every palette matrix the chains refer to, 82,224 trace entries (11,424 RenderMesh), 1,770 delayed nodes, 621 load chains (the sets' own buffers among them), nothing refused, no word unknown. Negative controls: a SEAL 0.5 over, the palette 0.001 off -- 34 of 34 frames differ |
| 17/19 with the player, 50 | a player's SEAL (the first of each map's): its render map (CWorld::AddShadow's CRenderMap; op 50 its state), RenderWorld's shadow pass (`pkt::frame::shadow`: Update's view from the light and its packet, RenderMeshShadow / RenderNodeShadow, VuUpdate's one-packet branch, zVid_FrameRestore, the camera block again), BuildLightMapList's shadow and VuShadowMap | **agrees** (`pkt/tests/chars.rs`, `CHARS_MAPS=all`; `CHARS_AI=1` the old all-AI run): 34 maps x 3 views, 102 frames, 43,450 kicks, 104 MB of VIF1 stream, 499 shadow-map passes, the render maps bit for bit (axis, the three matrices, worldToUV, the light's place and range, the packet); nothing refused. Op 19 (`client/tests/charimage.rs`): 34 maps x 2 views, GS memory byte for byte, the GPU 100% within 8. Negative control: the shadow's opacity +1 differs on every frame with a shadow-map pass. Found in the port: CRenderMap's `up` read the stack and its SCISSOR word's `1UL << 32` overflowed on the host (decomp a151ec83, Z_PORT) |
| 19 with SEALs | SEALs' pictures: three AIs a map (the first in its creation pose, two posed by scripts) made in the port (ops 25, 26) and with `client::seals` here, drawn by the port's RenderWorld through its VU1 into gs.c against `Pipeline::world_frame` (`client/tests/charimage.rs`, `CHARIMG_MAPS=all`) | **exact**: 34 maps x 2 views, 102 SEALs -- the CPU model's 4 MiB of GS memory byte for byte on all 68; the GPU 100% of displayed pixels within 8 (54.7-inf dB) |
| 18 grid | the world's grid: each cell's atoms, both clutter lists, the props | **agrees**: 34 maps, 41,676 atoms, 22,726 props in 31,771 list entries |
| 16 texmgr | the texture manager after LoadWorld: every buffer (name, overflow test, start/next/end, library, chain, storage, its palettes and handles with each handle's `m_gsAddr`), every texture's address, gsWords, TEX0/MIPTBP1/MIPTBP2, palette link and mip parents, every palette's address; then two command scripts (each buffer Load+Signal in order; then in reverse Hookup, Load -- the relocation path --, Signal, RelocateAll), each Load's chain quadword for quadword with its refs and GIF stream | **agrees**: 34 maps, 646 buffers, 984 chains (789,704 quadwords, 98,344 refs), 78,104 handle addresses, nothing refused. Through `gs`: each buffer's chain fed to PATH3 and 25,800 textures (183.5 M texels) decoded by `gs::tex` at their relocated TEX0/CBP equal a decode of their own pixels and CLUT; not compared: 191 indexed textures with an odd TBW over two page rows (the page is two TBW units wide: the GS folds them onto themselves) and 27648 texels of 27 textures a LATER load in the same buffer overwrote (the buffers pack by gsWords, not by the swizzle's footprint). Negative controls: a TEX0 one block off fails in 458 buffers; a chain with one BITBLTBUF a block off differs from the oracle's |
| 15 flag 4, VU1 start-up | `client::vu1init` (the disc's chains) against the snapshot before a fresh oracle's first frame (MP1, M51) | **agrees**: VIF1's 1,050 state words, VU1's 157 registers, 16 KB data, 16 KB micro -- but VIF1's last code (the port's a NOP: the start-up's FIFO kicks end in zSysFifoKick's pad; with `need` 0 never read). Negative control: no 0xCD fill, 4,064 words differ |
| 15 flag 4, end to end | `client::pipeline` from the start-up on, frame after frame, against the port's XGKICKs, each map from a fresh oracle | **agrees**: 34 maps x 3 cameras, 42,611 groups, 1,316,668 XGKICKs (11.87 M quadwords); 72 frames followed to the specular frame's unknown words. Pointer words (two bases) land only in GIF tag word 3 of tags with NREG <= 8 (69,756 words: unread). Negative control: VU1's memory unfilled differs on 34 of 34 maps |
| -- vu | VU1 launches from their recorded state, and the VIF1 stream fed whole | **agrees**: 140,000 launches (front end, mission load, M51 in play), 129.6 M instruction pairs, 570,110 XGKICK packets (5.3 M quadwords) -- end pc, both clocks, every register, data memory, every packet; the VIF replay of 41.6 M stream words reaches every launch's before-state exactly |
| 21 loc | CStringTables::Load: every entry (id, MSG_ID, LOCALIZED) in sorted order, the 17 name buckets | **agrees**: all 8 locale tables on the disc (STATES: UIMn, HUDC, UIX, UIMPX, ALB, ALG, BRAZ, RUSS), 2,865 entries |
| 22 font | C2DFont::Load over fonts.rdr: textures, scalars, drop shadow, every glyph and piece | **agrees**: both faces (font_titlebar_01, font_text_01), 350 glyphs |
| 23 string | C2DString::Load + MakePacket through a batch relocator: the kicks and the VIF1 stream (the font texture's select read through its ref) | **agrees**: every UIMn string in both faces at four placements (plain, centred and scaled, right-aligned and bright, a colour set; `UI_STRINGS=all`): 11,296 strings (the 336 with newlines among them: C2DString's `GetSpacing` answers 0.0, OVL1 0x1FE1A0), 12,024 kicks, 3.61 M VIF1 quadwords, none refused. Negative controls: a pixel right (44 words), no blending in the PRIM word (1) |
| 27 menu_image | the front end's texture state (LoadWorld("ui"), the design's libraries GetLoadedLibRef'd and HookupLib'd, CDblBufTextureRelocator::Init), then C2DBitmaps through the relocator | **agrees**: every texture of ui2d and uibf (44), twenty again and one twice running (the cache) -- 66 images' VIF1 streams (the relocated select through the reference), 65 relocator loads' chains, TEX0s after the select update, GIF streams (183,650 quadwords) but one: SplashLogo.tif (512 KB) -- MakeChain's second ref starts 0x80000 into the pixels, past the first's 0x7FFF0, and sends the archive's bytes after them, which `texmgr::gif` does not hold |
| 24 design | CGameDlgDesign::LoadFromRdr of a dialog | **agrees**: 101 of the 103 dlg*.rdr in the front end's reader archives (3,541 controls and objects, 1,447 actions); 2 refused (dlg_equipment_main/_mp: a library named through a UI variable, the manager's run-time value) |
| front end, recorded | the port's own run (`tools/fe_record.sh`: title, the main menu's navigation, New Game, rank, controller screens, the first briefing; `PLAT_PAD_FIELDS=1 PLAT_VU1=1`), its GS recorded over ten 3-field windows | through `gs` (`examples/fe_frames.rs`): 30 of 30 fields 100% of pixels within 8 of the port's frames. This side's string packets (a TEXT object at its design place, the spec's scale, colour, justification and font) found word for word in the fields' PATH2 data: 25 of 27 distinct TEXT objects on six screens; the two not found are text the screens' scripts set (`DescriptionText`) |
| front end, menu walk | `ui::menu` built from each recorded screen's design and walked (backplane, then foreplane): each 2D packet looked for in the field's PATH2 data in the walk's order (`examples/fe_frames.rs`); `tests/menu.rs` every dialog's tree | dlgSelectRank 15 of 18 packets in order (translucent images through the opacity stack, the buttons' backgrounds and captions), controller presets 20 of 21 and 11 of 12, the main menu 3 of 15 (its buttons are the 3D roller's); every miss a script's doing (the fader faded to 0, arrows at 86, a focus moved by ActivateButton, captions set) -- none out of order. 101 dialogs' trees: 3,583 nodes, 1,645 under another object |
| front end, executor | `ui::exec` + `ui::fe` against the port's `PLAT_ZANIM_TRACE=4` record (`ZANIM_TRACE=4 tools/fe_record.sh`): from the run's FIRST screen (dlgIntroScreen: CMenuState::Init's load, ticked in its frame; global_valves.rdr and CMission::Init's valves; the memory cards by port -- a formatted, empty card in port 0, none in 1, as fe_record.sh runs it), each frame run with the port's frame time and pad (`examples/fe_replay.rs REC dlgIntroScreen.rdr`), every CmdTick (anim, sequence, place, type, result) in order, the valves changed, the screens loaded -- frame by frame, not by field (the card's thread moves the fields) | **agrees**, rec3 to its end: 4,443 frames, 14,417 of 14,417 commands -- the intro and its memory-card scripts, the main menu's navigation, New Game, Select Rank, both controller screens and their pop-ups, the Albania cinematic, the briefing with its padlocks (DoAllSelCharsHaveLockedEquip1-3 over PreOpen's custom character types), its teletypes (ON_TTY_DONE) and tabs. felogic-rec7 (test/fe.pad: on through ARMORY, the equipment screen's buttons walked, DEPLOY; recorded after decomp e387becc) **agrees whole from boot: 5,308 of 5,308 frames, 13,608 of 13,608 commands, the UI variables' strings every frame, and `Outcome::Deploy` (m51, UiCharSet 4, the four UiCharTypes' item/ammo/count/mags) = the port's game state at CLoadState::Init**. rec5's divergence (the Dimone button's CompareValues on Seal3Name) was two port layout bugs, not front-end logic (CLAUDE.md). felogic-rec8 (test/fe_equip.pad: the fireteam's primary, secondary and equipment 3 changed, then Alpha's primary, secondary and equipment 3, twelve Choose* commands in all: `equip::Choose`) **agrees whole: 8,260 of 8,260 frames, 38,173 commands, the UI variables every frame, and the Deploy loadout = the port's at the load, field for field (item/ammo/count/mags: e.g. Alpha's HK5SD, 9mm Pistol, Satchel, Double Ammo Load; the others' M4A1 SD and AN-M8)**. lodLevel (SetDynamicLOD over the record's procTime), NumMultiMissions and NETCNF_REQUIRED are modelled, nothing is copied from a record but the boot frame's lodLevel and the card's unwritten slot. `tests/fe_record.rs` holds every record present (SOCOM_FE_RECS). `fe_nav` (1/60 s, no record) reaches DEPLOY: `Outcome::Deploy` with m51 and the four SEALs' loadouts |
| front end, scripts drawn | `fe_frames` with `FE_EXEC=1`: the executor's menu at each recorded field walked, its packets looked for in the field's PATH2 data | every modelled packet found, in order: main menu 12 (VERSION's UI variable not modelled), Select Rank 18, controller presets 21 and 12 (the pop-up's Draw not modelled); before the executor 3/15, 15/18, 20/21, 11/12 |
| front end, drawn by this side | `client/examples/fe_draw`: `ui::fe` on the record's frames from boot, `client::front` drawing every frame; at each recorded field the GS at the port's state before it takes this side's frame (the last swap's restore, the backplane, the ui world, the foreplane) against the field replayed: GS memory, the streams line by line as the GS reads them | **exact** (4 MiB byte for byte, every PATH1/2/3 register and vertex the GS reads): 30 of 30 fields of rec3 -- the intro's memory-card pop-up (700-702: CPopUpDialog::Draw, its CWrappedText lines), the main menu with its 3D roller (960-1162: 18 XGKICKs through VU1 a field; `FE_UIVARS=0`: rec3's port predates its VERSION fix, see below), Select Rank (1700-1702, 1850-1852), the controller presets (2200-2202) and their save pop-up with its pulsing YES (2600-2602), the briefing (3300-3302, 4300-4302: three CTeleType::Draws with their cursors, the scissor, OverImage1 named through mission.rdr's UI variable). The double buffer's parity is modelled from boot (CMenuState::Init's frame draws nothing) and agrees with every field's restore. rec8 (socom-port ebe6a15 with decomp 0dd7c36b, test/fe.pad through ARMORY, 36 fields): the same 27 fields exact WITH dlgMenu's VERSION text drawn; the equipment screen (4300-4302, 4700-4702, 5100-5102) every 2D object drawn, its names and loadouts now the port's too (rec5's port drew those TEXTs empty: the same CUIVariable view), 2,707 bytes off -- the Dimone button's caption (WARDOG), which this side's executor leaves empty: the Seal3ButtonCap CompareValues divergence at frame 5,044 (`ui::fe`'s, not the drawing's) |
| 30, 31 fe_run / fe_node | the port's front end run as main runs it (StartPlay, VERSION_STRING, theGame.Tick on test/fe.pad) to the main menu, a node read back | dlgMenu's VERSION TEXT holds VERSION_STRING ("SOCOM 2 r0001 17:22:21 Oct 11 2003") -- it was EMPTY in the port before decomp 0dd7c36b: zui_2d.cpp's CUIVariable view put the value at the object's start, where the host has UIVarMixin's table pointer, so UpdateUIVar formatted nothing. The PS2 (MW: the value first) shows the string; this side draws it |
| mission, the SEALs' kits and crews (lane M2) | LoadVehicle's SEALs as PostCreateSeal finishes them: the kit's item models (`CZKit::InitItemModel`: the null model's, then each weapon `SetItem` takes -- zweapon.rdr's `ModelName`, mode 2, lit through its tree, an instance named by its fire class, `GetIDType` / `FireClassOfId`; `gamez::chars::Cast::make` with `Cast::weapons`), hung where the port's first tick put them (ChangeToRifleMode: taken from the record's tree); each vehicle entry crewed as `CreateCustomCharTypes` renames it (`UiCharType<n>` made from DEPLOY's loadout over the entry's type; the others vehicles.rdr's `character`) | **agrees** with the port's record (`viewer --mission-from RUN_LOG`): M51's 37 SEALs, every node of the record's trees made and posed, none extra (rec3: 14 nodes a SEAL and bravo2's 13 were missing before -- bravo2 is UiCharType4, not the first type of its model) |
| mission, drawn by this side (lane M2) | `viewer --mission-from RUN_LOG` with `MSTART_FIELDS=DIR` (socom-port `tools/mstart_record.sh`): every record frame posed (`[ms] T`: the SEALs' trees), its camera (`[ms] W`: the pipe's camera, CVisual::m_camera -- the opening cutscene's, not the world's; its own FOV), its see-regions (`[ms] R`) and drawn (zVid_Swap, RenderWorld, FIFO_Load(TexPhase[0])); at each recorded field (the frame whose W line last precedes the field's `[frame]` line: zVid.frameNumber is not the field) the GS from the recording's state, the field replayed against this side's frame | see "the mission's fields" under the GS table |
| mission, recorded (lane S1) | `sim` against the port's own mission run (socom-port `tools/sim_record.sh`: test/sim_walk.pad / sim_turn.pad, the front end to M51's DEPLOY, the opening map aborted, then idle, walk, run, turn, strafe, back up, the stance button light and hard; `PLAT_VCLOCK=1`, the pad in lockstep: two runs of each script agree line for line) | **agrees**: the pad's sticks every frame (walk 926/926 x2, turn 852/852 x2) and the controller's throttles, aim and m_138 on every frame the player ticked (60/60 x2, 57/57 x2; 13 and 9 with the SEAL driven); negative controls disagree (ReadControlFile's stick types: 652/926; another layout: refused). Few frames tick: the port's scheduler runs one frame in 33 after the opening -- `theReco.m_running` (the recogniser listening) holds it, not yet explained. Not written: the stance machine, the blender's motion and ComputeNextPosition, the collision |
| mission, every frame (lane S2) | `sim` against the port's mission records made after the scheduler fix (socom-port `tools/sim_record.sh`; walk, turn, move, stance x2 each, every pair equal line for line). The "one frame in 33" was a port layout bug, not a headset: reco.cpp's CTCM view read the radio menu's mode at the root node's TCM_STATE (decomp 656c2370), so the recogniser restarted itself every 31 frames | **agrees on every compared frame**: the pad (walk 1317/1317, turn 1221, move 2427, stance 1971 -- the pause menu's StopRumbler flush modelled) and the controller (1316, 1220, 1964, 1238 ticked frames; a prone SEAL's aim pitch refused); PreTick's cuts, Tick's turn cut, velR and the **heading run free** (walk 1318/1318 frames, turn 1222, move 2272, stance 1829; negative control: the turn rate +1 ulp -> walk 584, turn 383); the scripts' frames and m_10 (933, 1003, 2185, 1734 anims); **the stance button** (its statics and m_desiredState every frame; stance1's six changes crouch->stand->crouch->prone->crouch->prone->stand all from the pressure); **the blender's velocity** (GetVelocity x and z: walk 778 of the 779 ticked, turn 778, move 2174, stance 1731; the rest are mission-camera frames, `m_doPostTick` off) and `m_next_velw`/`m_f44` through the VU0 program. **Position** (x, z = a + f44): walk 779/779 ticked, turn 746 (first divergence frame 794: a step up, ComputeNextPosition's Hit1100 probe -> func_0054A6D0 lifts f44), move 1287 and stance 1416 (frame 1002: the stand-up anim 17's f44 is not applied -- PrePostTick's func_005483D0). Not written: the blend machine choosing the anims (the record's are taken), the step/wall probes and the altitude (collision with _GEO), the opening camera's first frame (Tick returned with m_doPostTick set). The front end on the same port (S1's scePad2Read fix in it): fresh test/fe.pad and fe_equip.pad records agree whole with `ui` (5,308/5,308 frames, 13,605 commands; 8,260/8,260, 38,176 commands, the UI variables and DEPLOY) |
| mission, the blend machine (lane S4) | `sim::machine` and `sim::mrun` against the port's records made with the machine's lines (socom-port `tools/sim_record.sh` after its lane S4 commit: `[sim] k<phase>` -- the stack and the body's machine state after each phase -- and `[sim] T`, the anim types the game reads as variables; `PLAT_DI_TRACE=1`: `s4-{walk,turn,stance,move,slope}1`, `s4-wall2-1`); `tests/machine_record.rs` | **the body picks its own anims**: from each record's first frame to its last the machine runs on its own state -- the stance button from the pad's pressure, UpdateStance, PreTick's cuts on this side's stack (CanTurn and the blend tests its own), Tick's anim step, Tick_0's velocity -- and every stack (every blend's type, state, ctrl, flags, fraction, every anim's script, weight, rate, frame, fraction), every body field the k line carries and every `m_velM` agree bit for bit: walk 775 ticked frames, turn 775, stance 1728 (six stance changes), move 2170, wall2 1130 (crouch to prone against the wall), slope 2367; and the step run on the machine's velM (`step::run_chain_vel`) agrees on every ticked frame (m_f44 but the foot pins -- move 64, slope 60 -- onto the node, y, m_alt, m_1100). Negative control: the easing rates + 1 ulp diverge (walk frame 342, turn and wall2 302, stance 1190, move 1062, slope 1082). Inputs from the record: the controller's throttles (S1/S2 hold this side's to them), the stance button's pressure, the ground (`m_airborne`, the altitude's normal), the water, the item; **a weighted variant (PickVariant's `rand()`: the Seal set's crouch idle 18) takes the record's pick** (a draw popped again within the phase leaves the script unknown); OKToStand's and func_0054D620's rays are the record's `[di]` lines (this side's hits: every one equal), and InStateCrouch's root-height test (`m_root->m_pos.y < 9`, the last frame's smoothed pose) is whether the game cast OKToStand's ray (walk 260, turn 260, stance 60, slope 329, wall2 560 times; move 0). Refused, not met by these records: the special sets (defuse, 0x44D408, turret), the pistol, the overlay (reload, swap), carries, peeks, hang, ladder, the air and the jump, the fall's and climb's blends, callbacks run, homing, stunned |
| mission, collision (lane S3) | `sim::collide` and `sim::step` against the port's records made with every grid query traced (socom-port `PLAT_DI_TRACE=1 tools/sim_record.sh`: `fix-{walk,turn,move,stance,slope}1`, `fix-wall2-1` (test/sim_wall2.pad: the wall east of the insertion pushed along at angles, prone and crouched against it), the `[di]` lines and the phase lines' `pp`, `pq`, `ib`, `sw`, `ws` groups; two runs of walk, turn, stance and wall2 agree line for line but the trace's own noise -- a set's unused word bits and an altitude set's unread tip). The trace found a port bug first: **no SEAL's delayed probe ever kept a hit** -- seal.cpp's table of the fifty probe sets is the image's (OVL1 0x3DE940), holding the PS2's addresses of statics the host never constructs (buffer count 0); decomp 3768a518 reads a host table under Z_PORT (PS2 objcmp: 672 units, 0 differ). Records made before it have the player walk through walls | **agrees**: every grid query of the mission, hit for hit and bit for bit (walk 20,689, turn 20,306, move 50,593, stance 40,435, slope 55,128, wall2 31,001 queries: rays, altitudes, the delayed batches; the camera's under its collision flag through the materials' VOLUMETRIC; hits on nodes the mission made -- a SEAL's limbs, an entity -- counted apart: move 6, slope 17; negative control: the flag ignored, 76 rays differ). On every frame the body ticked (walk 776, turn 776, move 2172, stance 1729, slope 2369, wall2 1132): Tick's gate (`m_f40`, every frame -- **the opening camera's first frame is the controllers' switch** `data_003DF1B0`, off while a mission camera plays: CSealCtrl::Tick answers false and the body's Tick returns before its anim step), ComputeNextPosition's `m_f44` (the foot pin through a turn counted: move 64, slope 60), the step onto the node (x, z and y), `m_alt` and `m_1100`, chained from the record's velM: **past turn's 794 and move's 1002** (1002: the down probe's region mask leaves every node out -- no ground, m_alt kept). wall2: probes with hits on 275 frames, the step changed by a wall on 232, 450 probes ahead, prone against the wall 70 frames. Negative control: the probes' hits thrown away -- the frames a wall changed the step differ, exactly (turn 737 of 776, wall2 900 of 1132). Inputs from the record: velM (the anims' choice), PostPreTick's probe rays, the blend tests (`ib`) |
| front end, scripts | `ui::zanim`: RUN/UIZANIM.ZAR's sets, anims, sequences and commands (`examples/fe_zanim.rs`) | 95 sets, 1,525 anims, 1,935 sequences and 26,418 commands tiling; the 124 UI commands of the port's recorded run (`PLAT_ZANIM_TRACE`) all found in their anims, verb and argument |
| GS | what | state |
|---|---|---|
| `gs` | 54 recorded fields (front end: main menu 1000-1011, briefing 2700-2711; M51's opening cutscene 4300-4319 and 5100-5109) and a gsreplay field, each replayed from gs.c's state | **exact** with gs.c's sampler inputs: tags, counters, all 4 MiB, registers, CLUT, queue, paths, displayed frame; with its own decode every texture gs.c read agrees but those the field drew into, which gs.c samples stale |
| the mission's fields (lane M2) | M51 from DEPLOY, the opening cutscene (socom-port `tools/mstart_record.sh`, rec6: fields 5340-5342, 5360-5362, 5400-5402), each against this side's frame from the recording's state (`viewer --mission-from rec6/run.log`, `MSTART_FIELDS=rec6`) | **not exact**: 0 of 9 fields. What agrees: the double buffer's parity after the first field (taken from it: the load's menu-world frames swap an unrecorded number of times), the texture buffers (DEPLOY's doSetupBuffers reads no dyntex.rdr: TexBufParams 0.2, not the map's 0.24), the restore, FOGCOL, the shadow pass's set-up, and PATH1 -- the world's XGKICKs -- line for line past the texture addresses for 94-97% of each field (5341: 104,749 of 111,127 lines). **First divergence** (every field): TEX0's TBP/CBP at PATH1's line 4 -- the world buffer's relocation puts textures elsewhere, because PATH3 differs from its first upload: the port first loads 25 textures into the default buffer at 0x2BC0 (its `next` 0x2DA1 at the frame; this side's stays empty), and its character sets are a texture larger (the weapon's: player 10, this side 9) and include sets this side never makes (sky, door02, bunker_turret01, car). Past the addresses: the river's scrolling UVs (CTextureFXManager's ScrollTexture: tick state, not modelled; 5341 line 68,374), then PATH2 -- 52 lines here against ~30,000: Particle::Render's sprites (~280, prim 0xF6), the alpha pass's triangles (CAlpha::Render, ~1,700), the post effect (func_0033B5B0/0033B570's 31-quadword passes; the port's picture is brighter), the overlay, the HUD (CLetterBox mid-slide, "X TO ABORT", the objective text) |
| the mission's fields (lane M3) | rec7/rec8 (socom-port `tools/mstart_record.sh` after port 26e24e8: `[ms] W ... F <vblank>`, after RenderWorld `[ms] A` (the alpha list) / `O` (overlay) / `P` (particles' textures) / `S` (each character set's m_visible), `[ms] X/Xf` the texture effects' ticks, `[ms] L` the letterbox, `[ms] Z` the overlay's pixels). Modelled: CMission::Open's character sets (OpenDecals' PERSON decal with every character's textures, the others and the mark list's blood decals with the world's decals, `AddCustomCharacters`: sky, door02, bunker_turret01, car, gas_pumpsnstuff, building_interior -- every set the port makes, each its size), the alpha buffer's list (the frame's, light map, overlay, decals, particles), the scrolling textures (`gamez::texfx`: LoadWorld's 14 effects, the port's; Tick/ScrollTexture/LimitUVs over the archive's own UVs), the letterbox's bars. From the record (tick state): the effects' dt, the overlay and the particles' texture names, the overlay's pixels (RandomizeOverlay: the host's rand; the line after the frame's -- its alpha chain goes out after the tick), the letterbox's slide | **not exact**: 0 of 12 fields (rec8). PATH3 the port's up to the HUD's 189 uploads at 5340-5342, 5360, 5401, 5402 (was its first line); the alpha list the port's there. PATH1 the port's to line 98,465 of 104,628 at 5340 (the common set's nodes: rec8's `[ms] S` counts 11 -- the AI map's pickups, ftsFixupAiMap, not made here), to 2,550 at 5341/5342 (a light_map.tif select the port has rewritten before that draw); 5360-5362, 5400-5402, 5500: the first TEX0 (line 4) -- the character sets' parity: rec8 5348 sees only `sky`, this side player, able2 and sky (the SEALs' boxes: tick state). 5402's display 99.4% within 8. Past the world: PATH2 (the post effect's two passes, the HUD's phases, ~30,000 lines). After the cutscene (port ~5680) the game is paused under a HELP pop-up: the port's picture is the restore's fog colour (0x4a4a48) doubled by the post effect (152,152,148), the world's 88,000 PATH1 lines drawn and not seen |
| 19 world_image | the viewer's PICTURE: the same frames drawn by the port's own code end to end (RenderWorld with its FIFO texture commands serviced by InterruptFromVIF1, CCoreState::Tick's world-buffer load, zSysFifoEnd, zVid_Swap's registers and restore) through its VU1 into gs.c, against `Pipeline::world_frame` into the CPU GS model and the GPU; each map loaded as a mission (op 20: readerm.zar's dyntex.rdr) | **exact**: 34 maps x 3 cameras, 2 frames each -- the CPU model's 4 MiB of GS memory byte for byte, the display registers equal; the GPU 100% of displayed pixels within 8 (54-inf dB, worst MP2 camera 1). With the port's kicks fed a frame late (`IMG_LIVE=0`) MP2 differs: see the traps |
| `render` | the same fields on the GPU (RX 580 Vulkan; lavapipe on a sample) | every frame-buffer the fields draw 100% of pixels within 8 of gs.c's and of the port's frames (front end 60-90 dB PSNR, M51 45-55 dB); M51's half-size post-effect buffer agrees with the model's own render (51-62 dB), not with gs.c's stale sampling |

## Testing

```bash
cargo test                       # unit tests; the oracle tests SKIP without the oracle or the disc
cargo test --release -p gamez --test oracle -- --nocapture    # ~50 s, disc-wide
cargo test -p overlay -- --nocapture                           # ~14 s: both overlays from the disc, byte for byte
```

The packets (`cargo test --release -p pkt --test oracle -- --nocapture`): `PKT_MAPS=all` (or
"mp1,m51", the default), `PKT_PER_ATOM=0` for whole frames only, `PKT_VU=0` without the VU1 check
(which runs the oracle with `PLAT_VU1=1`: the game's microcode, out of the oracle's snapshot at
run time). All maps ~1 min.

The frame pipeline: `cargo test --release -p client -- --nocapture` (`tests/vu1init.rs`, the
start-up against the snapshot; `tests/endtoend.rs`, `E2E_MAPS=all` ~3 min, "mp1,m51" by default).
`cargo run --release -p client --example frame -- MP2 3` times a map's frames on the CPU GS
(`WORLD=1 EYE=x,y,z YAW= PITCH=`: RenderWorld's frame from a camera; under valgrind's callgrind it
is the GPU-less profile). `tests/threaded.rs` (`THREAD_MAPS=all`, ~50 s): the threaded,
transfer-skipping `world_frame` against one thread feeding every transfer, GS memory with the
frames drawn by `gs::soft` equal after each frame.

The viewer (the disc from `$SOCOM_ISO` or `run/socom.iso`):

```bash
cargo run --release -p viewer -- MP1          # a window (RenderWorld's whole frame); --list names the maps
cargo run --release -p viewer -- M51 --shot cam.json out.png   # headless, two frames, a PNG
cargo run --release -p viewer -- MP2 --bench 60                 # headless, timed
```

Its speed (RX 580, i7-3770 shared with other work; `--bench 60 --nosync --cam`, the window's
path; `crates/viewer/tools/identity.sh bench` runs master's build and this one interleaved):

| frames/s (per frame: VIF1+VU1 / GS ms) | before (master 57a14c6) | now |
|---|---|---|
| MP2, inside (`{"eye": [850, 90, 836]}`) | 28 (18.8 / 12.9) | 49-54 (16.6-17.4 / 12.6-14.1) |
| M51, inside (`{"eye": [619, 20, 470]}`) | 37 (10.5 / 13.4) | 59 (10.0 / 12.2-12.9) |
| MP1, inside by the outhouse (`{"eye": [1880, 110, 1130], "yaw": 30}`) | 21 (26.3 / 15.8) | 34-35 (24.4-25.8 / 16.2-16.9) |
| MP2 / M51 / MP1, the default camera turning | 29-30 / 29-34 / 54-59 | 52 / 56-64 / 73-88 |

Before, a frame cost the sum of its stages (packets + VIF1/VU1 + GS + the GPU's wait); now it
costs the longer of VIF1/VU1 and GS+GPU (`--bench` is headless: the window adds its present to
the GS thread's side, ~3-7 ms).

What changed: the GS and the GPU back end run on their own thread one frame behind the packets,
the present there too (the frame takes the longer of VU1 and GS rather than their sum); the GS
skips a whole texture transfer whose blocks already hold what it writes (the world buffer is sent
every frame, as the game sends it) and stores IMAGE data by run; VU1's arithmetic runs on the SSE
unit under the port's MXCSR, more of a planned block runs as Mops (CVT, the I bit, flag reads,
branches with their delayed VI reads settled at plan time), the VIF walk keeps its archive reads.
The output is the same byte for byte: `crates/viewer/tools/identity.sh check` (103 PNGs and GS
memory hashes on six maps against master's build) and `tests/threaded.rs` (all 34 maps). VU1 is
now the frame's bound on the heavy views (MP1's 2.5 M instruction pairs a frame); the next step
there is a compiler of planned blocks, not more interpretation.

Controls: W/S forward/back, A/D strafe, Space/C up/down (Shift 4x), left mouse drag or arrows to
turn, `[`/`]` previous/next map, P prints the camera as `--shot` JSON, F12 saves a PNG to
`~/.cache/socom-view/`, Esc quits. SEALs: N spawns one of the current type 40 units ahead and 10
below the eye, facing the camera (an AI, in its creation pose); T / Shift+T cycles the type (those the
map's world holds); M / Shift+M cycles the last SEAL's animation (the creation pose first, then every
script of more than one frame); `,` / `.` steps its time a frame back / forward; K plays / pauses it.
`--shot cam.json out.png --seal TYPE[:ANIM[:T]]` spawns one before a headless shot. `--untextured` draws with TME off; `--no-texmgr` runs without
the texture manager; `VIEW_NO_CULL=1` walks without RenderNode's FOV cull. Screenshots are
game-derived: never in a repository.

The texture manager (`cargo test --release -p texmgr --test oracle -- --nocapture`, ~4 min for all
34 maps; `TEXMGR_MAPS=mp1,m51` for some; `every_frame_texture_commands`: op 17's loads).

The picture (op 19): `IMG_MAPS=all cargo test --release -p client --test image -- --nocapture`
(~4 min; the port's oracle with `PLAT_VU1=1 PLAT_GS=1`): side-by-side PNGs (port | CPU model | GPU |
difference x4) to `~/.cache/socom-view/imgcheck/`. Which node draws a pixel:
`cargo run --release -p client --example probe -- MAP CAMERA X Y` (op 17's trace names the kick's
node; `PROBE_DOWN=y` looks straight down, `PROBE_NODE=name` lists a node's textures).

RenderWorld whole (op 17): `WORLD_MAPS=all cargo test --release -p pkt --test world -- --nocapture`
(~11 s), through VU1 `E2E_MAPS=all cargo test --release -p client --test world_e2e -- --nocapture`
(~2 min); the grid (op 18) is gamez's `every_grid`.

The characters (ops 25, 26): `CHARS_MAPS=all cargo test --release -p gamez --test chars -- --nocapture`
(~3 min, a fresh oracle per map; "m51,mp1" by default; `creation_pose` the bind). Their frame (op 17):
`CHARS_MAPS=all cargo test --release -p pkt --test chars -- --nocapture` (~2 min); their pictures (op
19): `CHARIMG_MAPS=all cargo test --release -p client --test charimage -- --nocapture` (side by side
into `~/.cache/socom-chars/imgcheck/`). The port's picture of one and this side's:
`cargo run --release -p client --example charpic -- M51 m51_terror01 seal_run 0.3` (`-` for the
anim: the creation pose; `EYE=x,y,z`, `DROP`, `CONTROL=0` the player's SEAL, which this side refuses)
into `~/.cache/socom-chars/` and `~/.cache/socom-chars/rust/`.

The `vu` replay (`cargo test --release -p vu --test replay -- --nocapture`, ~20 s) reads
recordings from `$SOCOM_VU_RECORD` (a file or a directory) or `$HOME/.cache/socom-vu/*.vu1rec`,
made by the port: `PLAT_VU1=1 PLAT_VU1_RECORD=$HOME/.cache/socom-vu/NAME.vu1rec,MAX,FROM_FIELD`
(the format is in `crates/vu/src/rec.rs`). They are game-derived: never in a repository. Without
them it SKIPs; `tests/programs.rs` and `tests/float_hw.rs` (the software rounding against the
host's SSE unit under the port's MXCSR) need nothing.

The overlay tests need the disc and the reference images (`$SOCOM_OVERLAYS`, the port's env.sh's,
else `../extracted/overlays`: what the decomp's `tools/decrypt_overlays.py` writes); without them
they SKIP. `cargo run --release -p overlay --example decrypt` runs the boot and lists every
stand-in it reached (`--trace`, `$OVERLAY_PROFILE`).

The oracle tests need socom2-native-port built beside this repository (`../socom-port`,
`make oracle` there; or `$SOCOM_PORT` / `$SOCOM_ORACLE`) with its run files
(`SOCOM_LOADER`, `SOCOM_OVERLAYS`, `SOCOM_ISO`, read from its `build/runs/env.sh` when the
environment lacks them). Without either, they print SKIP and pass.

### The front end

```bash
cargo test --release -p ui --test oracle -- --nocapture      # ops 21-24 (UI_STRINGS=all: every UIMn string, ~4 s)
# the port's reference (in socom2-native-port): tools/fe_record.sh ~/.cache/socom-fe/rec  (~15 min)
cargo run --release -p ui --example fe_frames -- ~/.cache/socom-fe/rec ~/.cache/socom-fe/shots
```

`fe_frames` writes port | gs | difference x4 per recorded field (game-derived: never in a
repository) and probes this side's menu walk's packets in each field's PATH2 data (in the walk's
order; each miss named, with what of it the field does hold: another alpha, another place).
`cargo run --release -p ui --example fe_zanim -- ~/.cache/socom-fe/rec` holds the scripts' decode
to the recorded run's trace (`FE_SHOW=anim,anim` lists anims command by command);
`cargo test --release -p ui --test menu` builds every dialog's tree.

The executor against the port's record (made by socom-port's `ZANIM_TRACE=4 tools/fe_record.sh
~/.cache/socom-fe/rec3`, ~15 min):

```bash
cargo run --release -p ui --example fe_replay -- ~/.cache/socom-fe/rec3 [SCREEN] [FRAMES]   # FE_VERBOSE=1
FE_EXEC=1 cargo run --release -p ui --example fe_frames -- ~/.cache/socom-fe/rec3 ~/.cache/socom-fe/shots3
cargo run --release -p ui --example fe_nav [-- "wait 3 tap down ... tap cross"]
# the front end drawn by this side against every recorded field (FE_VERBOSE=1: each path's
# differences; FE_ONLY=F one field; FE_DUMP=DIR the streams' lines); PNGs port | rust | diff x4
cargo run --release -p client --example fe_draw -- ~/.cache/socom-fe/rec3 ~/.cache/socom-fe/rust
cargo run --release -p viewer                                   # the front end in a window
cargo run --release -p viewer -- --fe-script "wait 2 tap down shot tap cross wait 5 shot"  # PNGs to ~/.cache/socom-fe/rust               # no record
# end to end, boot to DEPLOY (fe.pad's path: the intro's card prompt, New Game, rank, controller,
# the save prompt, the briefing, ARMORY, the equipment screen's buttons, DEPLOY), then M51's map
# and its first two frames (mission_M51_0/1.png): ~2.5 min
SOCOM_ISO=... cargo run --release -p viewer -- --out ~/.cache/socom-fe/rust/e2e --fe-script "wait 6 shot wait 6 shot tap cross wait 4 shot tap down wait 1.5 tap down wait 1.5 tap up wait 1.5 tap up wait 2.5 shot tap cross wait 5 shot tap down wait 1.5 tap up wait 1.5 shot tap cross wait 4 shot tap cross wait 4 shot tap cross wait 4 shot tap cross wait 4 shot tap cross wait 4 shot tap cross wait 4 shot tap cross wait 4 shot wait 10 shot tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 shot tap cross wait 10 shot tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 tap down wait 0.8 shot tap cross wait 20"
cargo run --release -p ui --example fe_replay -- ~/.cache/socom-fe/rec4 dlgIntroScreen.rdr     # from boot
cargo run --release -p ui --example fe_verbs -- common_brief | @AnimName                      # who calls what
```

The front end for a viewer (`ui::fe`):

```rust
let mut fe = ui::fe::Frontend::from_disc(&|| open_disc())?;   // the sets, dialogs, weapons, types, valves
fe.load(b"dlgIntroScreen.rdr");                                // the run's first screen (or dlgMenu.rdr)
loop {
    match fe.tick(dt, &pad) {          // pad: a KEY_STATE per button (ui::fe::pad), dt in seconds
        Outcome::Continue => {}        // fe.s.menu is the screen to draw (fe.drawn_menu(&tables))
        Outcome::Deploy { mission, loadout } => break,   // m51 ...; each UiCharType's weapons
        Outcome::State(s) | Outcome::Refused(s) => break,
    }
}
```

What the menus reach offline from a fresh card: New Game -> the rank -> the controller screens
-> the Albania cinematic -> M51's briefing -> ARMORY / DEPLOY. Online and LAN both go to
dlgMPswitch -> dlgNetLogin (the network's configuration: not modelled); the campaign's mission
selection (dlgMISSIONSELECTION) only through a saved game (Load Game) or a mission's debriefing
(GoToNextMission) -- its debug shortcut `CallMissionSelection` is called by nothing, and neither
is dlgMenu's `MissionShortcutSKB` (a text box whose MISSION_SHORTCUT goes to SetMission): no script
names either anim and no code string does (OVL1). What blocks Load Game -> dlgMISSIONSELECTION
offline, precisely:
- a card with a save: the port writes SaveGame0-6 on New Game, but two runs' saves differ (219 of
  1,952 bytes) -- at least the RTC (sceCdReadClock, the host's time): socom-port's PLAT_CLOCK pins
  it; whether that makes the saves identical is not yet measured;
- the handlers dlgMenu's load chain runs, none modelled: GetNumSavedGames over real SaveGame<n>
  (answered 0 now), DoesSlotHaveGame, LoadSavedGame (`theMemCard.LoadGame`: the save's UI
  variables and valves read back -- CUIVarManager::UnSerialize, the persistent valves) and the list
  box (LoadGameOnListBox);
- a port record of that path (a pad script from a card holding the save) to hold them to.

### The GS

```bash
# recordings: socom2-native-port's gs-record branch (PLAT_GS_RECORD, platform/gsrec.h); kept out of
# every repository, in ~/.cache/socom-gs/<name>/ (or $SOCOM_GS_RECORD)
cargo test --release -p gs --test recorded -- --nocapture     # exact against gs.c, field by field
cargo test --release -p gs --test negative -- --nocapture     # planted CLUT swizzle and blend errors caught
cargo test --release -p render --test frames -- --nocapture   # the GPU against gs.c and the port's frames
cargo test --release -p render --test negative -- --nocapture # a planted blend error caught
cargo run --release -p gs --example census -- DIR...           # what state the recorded draws use
```

`frames` writes side-by-side PNGs (port | wgpu | difference x4) to `~/.cache/socom-gs/sbs`
(`$SOCOM_GS_OUT`); `$SOCOM_WGPU_ADAPTER=llvmpipe` picks lavapipe. Without recordings or an adapter
with dual-source blending and blendable float32 targets the tests print SKIP and pass.

## License

MIT (LICENSE). The game, its data and its code are Sony's; none is here.
