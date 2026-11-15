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
2. **The world**: models (12) and visuals and meshes (13) done; a
   map's libraries, world tree and landmarks (14) -- the rules recorded in the port's oracle notes:
   the string table's walk, the flags set on load, the visual-key fallback
   (`N<i>_I<k>_V<j>[_L]`, failing it `N<i>_<j>`), instances resolving only against models already
   loaded, the landmark bit tests.
3. **The renderer** (wgpu), held to the port's frame dumps (`PLAT_FRAMES`: the game's own VU1
   microcode through a software GS), the front end and a mission.
4. Then input, the front end, the simulation, sound, LAN play.

## Crates

| crate | what | held to |
|---|---|---|
| `iso` | ISO 9660 reader (eqoa-rust-client-vanilla's) | the disc |
| `gamez` | the engine's data layer: `crc` CRC32String, `rdr` CRdrFile::Create and the zrdr finders, `zar` CZAR::Open/Fetch/FetchLIP, `package` CPackage, `files` CFileIO::Open's lookup, `tex` CTexture::Read and CTexPalette::Read, `node` CModel::Create's scene graph, `vis` hookupVisuals / hookupMesh / SetBuffer | oracle ops 1-13 |
| `oracle` | the client side of the port's `build/oracle` (tests only) | -- |
| `gs` | the Graphics Synthesizer on the CPU: `Gs::gif_feed` (gif.c's PACKED with A+D, REGLIST, IMAGE, PRE), the registers, 4 MiB of local memory with every PSM's swizzle (`mem`), host->local / local->local / local->host transfers, the CLUT load (CLD, CSM1 with the 8-bit swizzle, CSM2, CSA), texture decode (`tex`, TEXA), the vertex queue's kicks into `Draw`s with their resolved state, gs.c's rasteriser as the reference (`soft`), recordings (`record`) and the display read-out (`display`) | the port's gs.c, on fields recorded from the port (`PLAT_GS_RECORD`) |
| `render` | the GS's draws on the GPU (wgpu 30, offscreen): `GpuGs` on the `Gs` kick hook, a buffer per FRAME/ZBUF region at the frame buffer's resolution, written back into GS memory when the game reads it; `gs.wgsl` is gs.c's pixel pipeline with the blend as dual-source blending | the port's frames and gs.c's memory |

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
| 14 world | LoadWorld: the libraries, instances, the world tree, landmarks | next |

| GS | what | state |
|---|---|---|
| `gs` | 54 recorded fields (front end: main menu 1000-1011, briefing 2700-2711; M51's opening cutscene 4300-4319 and 5100-5109) and a gsreplay field, each replayed from gs.c's state | **exact** with gs.c's sampler inputs: tags, counters, all 4 MiB, registers, CLUT, queue, paths, displayed frame; with its own decode every texture gs.c read agrees but those the field drew into, which gs.c samples stale |
| `render` | the same fields on the GPU (RX 580 Vulkan; lavapipe on a sample) | every frame-buffer the fields draw 100% of pixels within 8 of gs.c's and of the port's frames (front end 60-90 dB PSNR, M51 45-55 dB); M51's half-size post-effect buffer agrees with the model's own render (51-62 dB), not with gs.c's stale sampling |

## Testing

```bash
cargo test                       # unit tests; the oracle tests SKIP without the oracle or the disc
cargo test --release -p gamez --test oracle -- --nocapture    # ~50 s, disc-wide
```

The oracle tests need socom2-native-port built beside this repository (`../socom-port`,
`make oracle` there; or `$SOCOM_PORT` / `$SOCOM_ORACLE`) with its run files
(`SOCOM_LOADER`, `SOCOM_OVERLAYS`, `SOCOM_ISO`, read from its `build/runs/env.sh` when the
environment lacks them). Without either, they print SKIP and pass.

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
