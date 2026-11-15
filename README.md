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
     repository.
4. Then input, the front end, the simulation, sound, LAN play.

## Crates

| crate | what | held to |
|---|---|---|
| `iso` | ISO 9660 reader (eqoa-rust-client-vanilla's) | the disc |
| `gamez` | the engine's data layer: `crc` CRC32String, `rdr` CRdrFile::Create and the zrdr finders, `zar` CZAR::Open/Fetch/FetchLIP, `package` CPackage, `files` CFileIO::Open's lookup, `tex` CTexture::Read and CTexPalette::Read, `node` CModel::Create's scene graph, `vis` hookupVisuals / hookupMesh / SetBuffer, `world` LoadWorld | oracle ops 1-14 |
| `oracle` | the client side of the port's `build/oracle` (tests only) | -- |
| `pkt` | a frame's per-visual VU packets: `vu0` the VU0 macro helpers (zmath_matrix, fov, the port's libvu0), `camera` CCamera's defaults / Load / Update / TestFOV / TestFOG, `spr` the scratchpad's packet ring and `CSPR::Kick`/`Copy`/`zSysFifoKick`, `frame` RenderAtom/RenderNode/RenderVisual/CAlpha::Render with NodeSetup, BuildNodeLocalLightList over the grid's lights, 0x3B6B20, VuUpdate and its builders, `vif` the kicks walked into the VIF1 stream | oracle op 15 |
| `vu` | VU1 micro mode and VIF1, interpreted (the port's `vu_core.inc`, `vu1.c`, `vif.c`): the game's own VU1 microcode run as the port runs it -- the timing model, round-toward-zero/FTZ/DAZ floats in software, XGKICK's packets; MPG, UNPACK, DIRECT, MSCAL/MSCNT | the port's recorded launches (`PLAT_VU1_RECORD`) |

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
| -- vu | VU1 launches from their recorded state, and the VIF1 stream fed whole | **agrees**: 140,000 launches (front end, mission load, M51 in play), 129.6 M instruction pairs, 570,110 XGKICK packets (5.3 M quadwords) -- end pc, both clocks, every register, data memory, every packet; the VIF replay of 41.6 M stream words reaches every launch's before-state exactly |

## Testing

```bash
cargo test                       # unit tests; the oracle tests SKIP without the oracle or the disc
cargo test --release -p gamez --test oracle -- --nocapture    # ~50 s, disc-wide
```

The packets (`cargo test --release -p pkt --test oracle -- --nocapture`): `PKT_MAPS=all` (or
"mp1,m51", the default), `PKT_PER_ATOM=0` for whole frames only, `PKT_VU=0` without the VU1 check
(which runs the oracle with `PLAT_VU1=1`: the game's microcode, out of the oracle's snapshot at
run time). All maps ~1 min.

The `vu` replay (`cargo test --release -p vu --test replay -- --nocapture`, ~20 s) reads
recordings from `$SOCOM_VU_RECORD` (a file or a directory) or `$HOME/.cache/socom-vu/*.vu1rec`,
made by the port: `PLAT_VU1=1 PLAT_VU1_RECORD=$HOME/.cache/socom-vu/NAME.vu1rec,MAX,FROM_FIELD`
(the format is in `crates/vu/src/rec.rs`). They are game-derived: never in a repository. Without
them it SKIPs; `tests/programs.rs` and `tests/float_hw.rs` (the software rounding against the
host's SSE unit under the port's MXCSR) need nothing.

The oracle tests need socom2-native-port built beside this repository (`../socom-port`,
`make oracle` there; or `$SOCOM_PORT` / `$SOCOM_ORACLE`) with its run files
(`SOCOM_LOADER`, `SOCOM_OVERLAYS`, `SOCOM_ISO`, read from its `build/runs/env.sh` when the
environment lacks them). Without either, they print SKIP and pass.

## License

MIT (LICENSE). The game, its data and its code are Sony's; none is here.
