# VU1 (and VU0) native: the scope

The user's decision (2026-11-24): **the native solution and no more interpreter.** The game's VU
microcode stops being interpreted at run time. Each microprogram becomes Rust over an explicit VU
state, and the interpreter (`crates/vu/src/core.rs` + `core/tc.rs`) stays only as the oracle the
native code is held to, bit for bit, the way the client is held to the port's oracle.

**Done (2026-11-25, lanes N0-N5).** Every VU1 and VU0 launch the game makes runs as native Rust
(`crates/vu/src/native/`), and the interpreter is compiled only with `vu`'s `oracle` feature (tests,
the fuzz, the replays, the live checks, the benches): the product build links none of it and panics on a
launch the native code refuses (README's lane vu1final row, CLAUDE.md's `vu` bullets). The final numbers:
140,000 of 140,000 recorded launches whole native, 0 wrong; the release viewer's interpreter symbols 295 -> 0,
text 15.07 -> 14.68 MB; `identity.sh` 103 of 103 against the pre-change build; `threaded.rs` 34 maps and the
missions, 0 differ; the recording suite's nine gate records byte-identical; per VU1 launch (b-mission,
callgrind) interpreter ~75.6 M a field (N3's) -> native 22.4 M with the oracle gate -> 18.3 M in the product.

What follows is the scope as written before N0 (2026-11-24). Every number below is either measured (the
method is given) or marked "not measured".

How it was measured (2026-11-24, scratch tools only, nothing added to the repository):

- **Recordings.** `~/.cache/socom-vu/{a-frontend,b-mission,c-mission-late}.vu1rec` are the port's
  `PLAT_VU1_RECORD` streams, 40,000 to 60,000 launches each. A scratch crate depended on `vu` by
  path and replayed every launch twice. The first run was timed (`set_micro_trusted`, as
  `vu --example bench` runs). The second ran with `coverage`, to get per-pair execution counts
  and per-launch-pc pair sets. All 140,000 launches matched the recording (0 wrong).
- **Plan statistics.** A scratch copy of `crates/vu` added one accessor, `plan_dump`, so the
  probe could read the plan and Sig counts.
- **Disc-wide.** The viewer binary (copied from `target/release/viewer`, the 19:59 build) ran
  all 34 maps, each at 4 yaws (0/90/180/270 via `--cam`), with
  `VIEW_VU_THREAD=1 VU1_REPORT=1 VU1_DUMP=… --bench 2`. Each run was a single process under
  `systemd-run --user --scope -p MemoryMax=6G`, and the whole sweep took 49 s.
  `VU1_DUMP`'s `.cov` holds the last frame of each run, so the sample is 136 frames. The map
  viewer draws no SEALs and no shadow, light-map or projected passes; the mission recordings
  cover those.
- **Disassembly.** EQOA's `vudis.py` (the EQOA port's `decomp/vu/vudis.py`),
  annotated with the coverage. A CFG walk from each jump-table target attributed each pair to a
  routine.

---

## 1. Inventory

### 1.1 The blobs: two, fixed, never rewritten

| | where | size | loaded by |
|---|---|---|---|
| VU1 microcode | `vu1_CodeSegment1`, r0001 OVL1 0x3D8270 (`client/src/vu1init.rs:24`) | **1,957 instruction pairs** (last non-zero pair 1956) | `zRndrInit` (decomp `src/gamez/zrender/zrndr_init.cpp:95-97`), once: the data chain (`vu1_DataSegment1`, 0x3DBFE0) first, then the code chain, after the EE's 0xCD fill |
| VU0 microcode | `vu0_CodeSegment`, OVL1 0x3D7540 (`sim/src/body.rs:202`) | **418 pairs** (2 MPGs: 256 + 162; chain tag qwc 210) | `zMath_Init` (`src/gamez/zmath/zmath_main.cpp:559-567`), once |

**Micro memory never changes.** Every recording has 0 MICRO/EEMICRO records after the first
load (a-frontend: 1, the load itself). The FNV hash of micro memory at every launch is one
value, `54fd066bea1fbaa1`, in all three recordings. All 138 `VU1_DUMP` `.micro` files (34
maps) are byte-identical (md5 `638cb8f0…`) and equal the recordings' image. So no
self-modifying code and no overlays are swapped in. A native implementation can key itself to
that one image and must **refuse any other**: check a hash at `load_micro`, because an r0004
image or another region's disc could differ.

### 1.2 VU1: one command interpreter, not separate programs

The game enters VU1 at only three pcs, and two of them are MSCNT continuations:

| launch pc | what | measured |
|---|---|---|
| **0** (MSCAL) | **the object header.** XTOP, reads the header's flag word: (a) a 2-quadword GIF prelude kicked (pairs 8-33); (b) the camera/model matrices multiplied, light vectors moved, the command list copied to qw 400 / 340 (35-148). It ends at the E bit on pair 872. | 34-109 pairs (mean 52-69), 0.6 kicks/launch, 13 distinct lengths |
| **873** (MSCNT after an end at 872) | **the command loop.** Pairs 873-883: XTOP, then per command `ilw.x vi05, 340(vi14)` and `jr 884 + tag`. Pairs 884-1005 are **a jump table of 61 `b` entries** (tag = 0, 2 … 120: `884 + tag`). Each handler returns with `b 876` (next command); tag 66 (`b 872`) ends the batch. | 104-29,251 pairs, mean ~3,500-3,750; 219-333 distinct lengths; 14-18 kicks/launch |
| **1656** (MSCNT after an end at 1655) | **the skinned mesh's second half.** Tag 82 (1568-1655) ends on its own E bit at 1655 to wait for the next unpack; the continuation at 1656 finishes it and goes back to 876 | 61-3,951 pairs (mean 709), 5.3 kicks/launch |

There are exactly two E bits, at 872 and 1655, so every launch ends at 873 or 1656. The
launch-to-launch transitions in b-mission are 0→0 17,375, 0→873 7,857, 873→0 7,708, 873→873
3,988, 1656→1656 1,813, 873→1656 629, 1656→873 481 and 1656→0 148. **The unit to translate is
the handler, not the launch.**

**The command list is written by** `CVisual::VuObjectSetup` / `VuBatchProgram` / `VuMapPasses` /
`VuUpdate` / `VuBatchProgram_Decals` (decomp `src/gamez/znode/vis_vu.cpp:689, 855, 946, 1438, ~1480`;
`VuCommand` at :229). That source names the tags:

| family (tags) | jump target(s) | pairs (static) | what (decomp's name / reading) |
|---|---|---|---|
| object setup: 104/112 (static), 106/108/110 | 356, 407, 396-402 | 40 each | the visual's opening command (104, or 112 with `m_bits.m_b17`) |
| skinned mesh: **82** + **102** | 1568 (+1656), 1477 | 88 + 28, 33 | `m_utype == 1` (CMesh): the palette/skin pass; it stops at 1655 |
| flag-8 pass: **6** | 711 | 41 | `m_flags & 8` |
| geometry start: 8 / 10 / 12 / 14 | 447 / 481 / 488 / 492 | 34-38 | 8 is the `data_004B4EB0` flavour; 10 follows 2; 12 is the `m_1c != 3` branch |
| **clip path: 2** (+ 76 / 78) | 1006 (1049, 1058) | 43 (+9, +34) | `data_004B4EB0 == 0` (`func_003B6B20`'s flavour): **per-triangle** work through `bal 1731` |
| clipper subroutines | **1731** (`clipw` ×3), **1882** (edge vs plane: `fmand` on MAC signs, DIV, interpolates 3 qw/vertex), 1874, 1684, 1510 | 143, 75, 8, 47, 58 | called with `bal vi02/vi15`, returning by `jr` |
| fog: 16 / 18 / 20 / 22 | 498 / 545 / 549 / 553 | 47-48 | `m_fogEnable` |
| lit: 84 / 86 / 88, then 24 / 26 / 28 / 30 | 187…, 648 / 694 / 699 / 704 | 13 / 46 | `lit` |
| local lights: 32 / 34 / 36 / 38 | 559 / 634 / 638 / 642 | 75 | `m_applyLocalLights && m_local_light_cnt` |
| tint: 92 / 94 / 96 / 98 | 1092… | – | `data_004B4A68` (the light tints) |
| **finish/kick: 40** / 42 / 44 / 46 | **752** / 847 / 859 / 863 | 61 / 12 | closing (XGKICK); 752 and 847 are also the `jr vi06` returns of the map passes |
| map passes: 48 / 50 detail, 52 / 54 specular, 56 / 58 light map, 60 / 62 shadow, 118 / 120 projected, 114 open, 116 | 1108 / 1142, 1234 / 1323, 1152 / 1147, 1392 / 1472, 1328 / 1387, 1101, 1104 | 34-89 each | `VuMapPasses`: each tail-calls 752 or 847 by `jr vi06` |
| 64 / 66 / 100 / 72 / 4 / 70 / 80 | 813 / 872 / 149 / … | small | VuUpdate's pair, end, the extra pass, the `m_1c != 3` branch, decals |

### 1.3 Where VU1's time goes

**Per launch pc** (native interpreter time, the trusted compiled path, single thread):

| recording | launches/field | pairs/field | interp ms/field | pc 873 | pc 0 | pc 1656 |
|---|---|---|---|---|---|---|
| b-mission (fields 3700-3736) | 1,081 | 1.33 M | 12.1-13.1 | 93.0% time (93.7% pairs) | 4.0% | 3.0% |
| c-mission-late (5000-5022) | 1,739 | 1.87 M | 17.3-17.4 | 93.1% | 4.7% | 2.2% |
| a-frontend | 32 | 0.02 M | 0.2 | 84% | 12% | 3% |

That works out to ~9 ns a pair on the recordings. The README's own `--play` figure (lane
vujit4, M51 seed 37) is 2,525 launches, **4.33 M pairs, ~70 ms a frame** at load 7, and VU1 is
the frame's bound.

**Per routine** (the share of executed pairs, attributed by the CFG walk; a pair's time is not
uniform, so this is a proxy for time, not a timing):

| routine (pairs) | b-mission | c-mission-late | 34 maps (viewer, each map weighted equally) |
|---|---|---|---|
| **1882-1956 edge clipper (75)** | **18.5%** | 10.7% | **36.7%** |
| **752-812 tag 40 finish/kick (61)** | **18.0%** | **23.2%** | 5.7% |
| **1731-1873 triangle clipper (143)** | 9.2% | 5.4% | **16.2%** |
| 711-751 tag 6 (41) | 7.8% | 7.3% | 6.8% |
| 498-544 tag 16 fog (47) | 7.7% | 11.3% | 5.0% |
| 356-395 tag 104 setup (40) | 7.7% | 8.1% | 6.2% |
| 447-480 tag 8 geometry (34) | 7.0% | 9.3% | 4.8% |
| 1006-1048 tag 2 clip path (43) | 5.0% | 3.1% | 5.9% |
| 1234-1322 tag 52 specular (89) | 3.7% | 2.7% | 0.3% |
| 648-693 tag 24 lit (46) | 3.2% | 5.8% | 0.6% |
| 0-148 pc-0 header (149) | 2.6% | 3.2% | 2.0% |
| 1108-1141 tag 48 detail (34) | 1.9% | 2.6% | 0.5% |
| 1568-1655 + 1656-1683 skinned mesh (116) | 2.2% | 1.5% | 0.0% (no SEALs in the viewer) |
| 876-883 dispatch loop (8) | 1.2% | 1.6% | 1.9% |
| everything else | <1% each | | |

**The clip path** (tag 2 + 76 + 1731 + 1874 + 1882) is **35% of mission pairs, 20% in the
later mission, and 62% averaged over the maps**. The top 10 routines, ~620 static pairs, carry
~88-93% of executed pairs.

**Op mix** (b-mission, weighted by execution): 58% of executed pairs have a NOP upper. **15.3%
are NOP/NOP**: latency padding that costs nothing natively. The lowers are LQ 15%, SQ 11.5%,
integer ALU ~20%, branches ~7%, FMAND 1.7% and DIV 1.3%. Statically: 1,448 NOP uppers of 1,957,
10 DIV, 3 WAITQ, 4 ERLENG, 2 WAITP, 3 MFP, **6 FMAND (739, 1291, 1525, 1531, 1900, 1903)**, 3
CLIPW (1743-1746), **13 XGKICK**, 17 BAL, 11 JR, and 19 I-bit pairs (LOI).

**Disc-wide** (the last frame at each of 4 yaws from the default eye; the full table comes from
`permap.py`, see below):

- **Pairs a frame** range from tens of thousands to 5.66 M (M73), and 3.86 M (M61), 3.43 M
  (MP83), 3.04 M (MP61), 2.95 M (M72), 2.86 M (M53), 2.16 M (MP2), 1.25 M (MP1). The clip path
  leads on 29 of 34 maps.
- **The exceptions**, where the map passes, tag 8, tag 6 and tag 104 lead: MP11, MP51, MP73,
  MP81 and MP9. MP83 is 23% local lights. **MP1 (the control map) is unremarkable:** 73% clip
  path, no specular, no tags 4/12/20/44/72/78.
- MP71 gave **0 launches** at all four yaws and MP53 almost none. This was not investigated
  (likely the default eye); those two maps need a camera before they count as sampled.
- **Tags dispatched by viewer and recordings together:** 2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 26,
  28, 32, 34, 40, 42, 44, 48, 50, 52, 54, 64, 66, 72, 76, 78, 82, 84, 86, 88, 100, 102, 104,
  112, 114, 116. Some appear on few maps: 28/88 only on MP82 and MP83; 52 on 6 maps; 32/34 on 4.
- **Never dispatched anywhere sampled:** 0, 14, 22, 30, 36, 38, 46, **56, 58 (light maps), 60,
  62 (shadow maps), 118, 120 (projected maps)**, 68, 70 (decals), 74, 80, 90, **92-98 (tints)**,
  106, 108, 110. Those handlers are live game paths, but no sample held to the oracle reached
  them.
- **Coverage:** 1,248 pairs reached by the viewer runs, 1,448 of 1,957 with the recordings
  added. The unreached ranges include 155-186, 206-232, 255-355, 1147-1233 and 1328-1476.

### 1.4 Timing variety: small (what makes a native translation tractable)

The interpreter's planner (`Plans`, `core.rs:2318`; `Sig`, `:2220`) made **151 plans over 134
block starts** on b-mission and **174 over 157** on c-mission-late. Only **10 starts have more
than one timing Sig**:

| start | Sigs |
|---|---|
| 876 (the dispatch loop, entered from every handler) | 6 |
| 146 | 4 |
| 1761 | 3 |
| 543, 1040, 1655, 1809/1834, 1872, 1882, 1955 | 2 each |

Two starts are unplannable (1765 and 1789, inside the clipper) and run pair by pair. So the
stalls, the Q/P visibility, the flag instances and the delayed branch-VI reads are fixed per
(block, Sig) and can be resolved once, at translation time.

### 1.5 VU0 (the simulation's collision, the quaternion apply, the fog)

418 pairs, with a stub table at pairs 0-17 (`b` per entry) and 11 E bits. The entries the client
uses:

| entry (pair) | target | pairs | caller |
|---|---|---|---|
| 0 | 401-416 | 16 | `client/src/vu0fog.rs:53` (fog: ITOF4, 255.0, MINI/MAX, FTOI4) |
| 2 | 288-334 | ~47 | `sim/src/collide.rs:570` poly (OPMULA/OPMSUB cross, FMAND, DIV) |
| 4 | 336-362 | 27 | `collide.rs:581`, continuing poly from vf29/vf06/vf08 **left by entry 2** |
| 6 | 83-277 | 195 | `collide.rs:307/320` box test: 6 slab tests, each DIV → WAITQ → FMAND twice |
| 10 | 18-51 | 34 | `sim/src/body.rs:247` CQuat::Apply |
| 14 | 279-286 | 8 | `collide.rs:633` load_plane (a cross product) |
| 16 | 364-378 | 15 | `collide.rs:599` to_world (SQRT, DIV, matrix) |
| 8, 12 | 53-81, 380-399 | | unused by the client (not seen) |

The README (lane vujit4) measured VU0 at ~70% of `--play`'s simulation, with per-launch
overhead dominant: `vu --example tiny` costs **434 host instructions for a 4-pair launch**.
Launches per frame: not measured.

### 1.6 A tooling defect found while measuring (fix before the lanes measure)

`VU1_REPORT=N` under `--play --bench` reports almost nothing. `VuProf::new()`
(`client/src/pipeline.rs:1094`) and the coverage vector (`:1102`) are created per VU1-thread
spawn, and that thread is respawned every frame. With `VU1_REPORT=100` nothing prints; with
`=1`, M51's first frame printed 2,055 launches / 3.16 M pairs and the other 59 printed **0
launches**. So the spawn holding the world's launches is joined (`settle()`) before the frame's
EndFrame reaches it, which suggests a `settle()` is back in `--play`'s per-frame path; CLAUDE.md
says not to add one. That cause was not verified (the newest commit, the live post effect,
reads the frame buffer and is a candidate). `VU1_DUMP` therefore holds only the last spawn.
The map viewer's frame is one spawn, so its numbers above are whole frames.

---

## 2. The native design

### 2.1 What a launch is, natively

```rust
pub struct VuMem { pub q: Box<[[u32; 4]; 1024]> }           // data memory (VU0: 256 qw)
// the state is vu::VuState as it is: vf[32], vi[16], acc, q, p, i, mac, clip, status, top, itop, tpc
pub enum Resume { At873, At1656 }                            // the E bits' delay slots
pub fn vu1_launch(st: &mut VuState, m: &mut VuMem, pc: u32, out: &mut Kicks) -> Result<u32 /*end pc*/, Refusal>
```

- `pc` must be 0, 873 or 1656; any other pc is a `Refusal` ("not a launch the disc makes").
  The pc-0 header is a function. The 873/1656 resume enters the command loop as a Rust `loop`
  over `mem[340 + vi14].x` with a `match tag` over the handler functions. A tag outside the
  table, or a handler not yet written, refuses (it never guesses).
- **Only the architectural state carries** between launches: `VuState` plus memory. The
  interpreter's timing (`Timing`, `core.rs:205`) starts afresh every launch (`core.rs:9-10`; the
  port's `run()` memsets `R`, `vu_core.inc:1088-1103`). That is what makes a per-launch native
  function possible. Lane vujit5 measured what carries: quadwords 240-279 (frame to frame),
  40-130, 424 and 720, plus vi9, vi11 and vf1-4 (chain to chain). Native code must write
  **every** register the microcode writes, including the dead ones, the link registers BAL
  writes (vi02/vi15) and the scratch VFs, because the end state is compared whole and a later
  launch can read them.
- XGKICK: the packet is read **at the kick** (`vu1.c:320`'s length walk, `vu::kick_length`) and
  appended to `out`, in program order relative to the SQs around it. The 13 kick sites become
  13 calls.
- The interpreter's API stays the shape the pipeline uses (`Vu1::run(pc) -> RunResult`). The
  native one fills `end_pc`, `kicks` and (optionally, §2.4) `steps`. `cycle` and `t` have no
  consumer outside `crates/vu` (grepped). They are dropped from the native contract unless a
  lane wants them as per-block constant sums.

### 2.2 Preserving each quirk the microcode relies on

All of these are already decided per (block, Sig) by the planner. A native translation encodes
the decision rather than re-modelling the pipeline:

| quirk | port / interpreter | native |
|---|---|---|
| **pair order** | the upper and lower of a pair read operands before either writes; an upper result lands after its lower (`tc`'s "deferred past its lower op") | compute into temporaries, then store |
| **delay slots** | the pair after a branch runs | duplicated into both arms of the Rust `if`, or emitted before the jump when it does not touch the branch's operands |
| **branch on a fresh VI** (analyzeBranchVI) | a conditional branch reading a VI written in the last few pairs sees the older value | the old value is kept in a local where the plan says so (the plan already settles it: "branches with their delayed VI reads settled at plan time") |
| **Q** | DIV/SQRT 7 cycles, RSQRT 13; a read before then sees the old Q; WAITQ stalls | a local `q_new` plus the plan's verdict per read. **A DIV still in flight at the E bit is lost** (`R.q_next` is applied only when `qp` reaches 0, `vu_core.inc:166-178`): the end `st.q` must be the old one in that case |
| **P** (ERLENG/WAITP/MFP) | EFU latencies | same as Q |
| **MAC flags** | `VU.mac` = the newest FMAC's flags at once (`vu_core.inc:556/638`); FMAND reads the instance visible 4 cycles on (`flag_get`) | at each of the 6 FMAND sites, the plan names which FMAC's flags it reads (e.g. 1903 reads 1899's at **exactly** 4 pairs). Compute MAC only for those FMACs and for the launch's last FMAC (the end `st.mac`). **Dead-flag elimination is a large part of the win**: the interpreter computes MAC for every FMAC |
| **CLIP** | `clip = (clip << 6 | bits) & 0xFFFFFF` per CLIPW (`:591`) | 3 sites, straight code; no FCxxx reads it in VU1 (grepped), but the end state does |
| **STATUS** | the port never writes it | not modelled (equal by construction) |
| **E bit / MSCNT** | the run ends **at** the E bit's delay slot (the loop breaks before advancing), and `tpc` is set there | return 873/1656; the delay-slot pair (873 and 1656 are NOP/NOP) is not run |
| **runaway** | `MAX_STEPS` 2 M pairs; unfilled memory makes the microcode run away (CLAUDE.md) | a budget counter in the command loop and the vertex loops, which refuses (`Refusal::Runaway`) rather than hangs |
| **memory wrap** | addresses `& 1023` qw (VU0: its size) | masked at every LQ/SQ/ILW/ISW/XGKICK |
| **JR to a computed pc** | `jr vi06` to 752/847 (the map passes' return), `jr vi02/vi15` returns | `match` on the value, with a refusal for any other value; BAL is a call that also writes the link VI |

### 2.3 Floats: exact with the port by construction

- The port does each op in SSE single precision under **MXCSR RC = toward zero, FTZ, DAZ**,
  with an exponent-255 operand read as ±FLT_MAX (`F()`, `vu_core.inc:32-90`). DIV has its own
  zero cases, SQRT takes `|x|`, MAX/MIN compare by integer key, and FTOI saturates.
- Native code uses **`vu::float::hw`** (`float.rs:342`): inline-asm `addps/subps/mulps/...`
  between the `hw::Rtz` guard's load and restore. Asm, because LLVM assumes the default MXCSR
  and would move or fold intrinsics (CLAUDE.md, the `float::hw` trap). One `Rtz` per launch
  (or per VIF feed).
- **No fused multiply-add**: MADD is `f_add(acc, f_mul(a, b))`, rounded twice. The asm keeps it
  that way.
- `tests/float_hw.rs` already holds `float::hw` = the software `float.rs` = the host SSE under
  the port's MXCSR on millions of operands. The native code calls the same functions, so float
  exactness is inherited, not re-derived.
- **The exponent-255 clamp** (`any_big`, one test per op) stays on any operand that can carry raw
  bits: LQ results, MFIR (a VI of -1 is 0xFFFFFFFF), MOVE/MR32 of those, and I. FMAC results
  under RTZ never reach exponent 255. A translation may track that provenance and drop the test
  where it is proven unnecessary; this is optional and held by the oracle.
- **No NaN or infinity reaches arithmetic** (clamped first, and RTZ saturates at FLT_MAX), so
  there is no NaN-propagation behaviour to model.
- **Non-x86 targets** (wasm, phones): `float::hw` is x86-64 only. The native functions are
  generic over a `VuFloat` trait with two implementations, `hw` and the software `float.rs`
  (`x4` and the scalar forms), which already agree. CLAUDE.md requires that "everything a run
  computes in floats must be the hardware's" while the guard is up, so a lane must not mix the
  two inside one run.

### 2.4 What the native code is generated *from*

The planner already computes every timing fact a translation needs. The first tooling step is a
committed, game-agnostic dev tool, `vu --example plan_dump`. It reads the micro image from the
user's disc at run time, runs the recordings or the viewer to collect the Sigs actually met,
and prints per (block, Sig):

- the stall before each pair;
- for each Q/P/flag read, which write it sees;
- for each conditional branch, whether it reads a VI's old value;
- the block's exits and its `dt`/`dcycle`.

Its output is game-derived and is printed, never committed. A lane writes the Rust handler from
the disassembly plus that dump, and the oracle (§3) catches the rest. Blocks with several Sigs
(876 ×6, 146 ×4, 1761 ×3, eight more ×2) need the dump to show whether the variants differ in
semantics (a Q, flag or VI read flips) or only in cycles. If only in cycles, which is likely
for the dispatch loop, one native body serves all of them.

---

## 3. The held-to test: the interpreter as the oracle

- **The interpreter moves behind a feature** (`vu/oracle`, a dev-dependency of the client, sim
  and viewer tests). The client binary links no interpreter. The `tc` handlers, `Plans`,
  `Track` and `run_tracked` stay with it. VIF1 (`vif.rs`) stays in the product: it is not the
  interpreter.
- **Per launch the oracle compares** the start (`VuState` + memory), the end (`VuState` +
  memory, word for word), the end pc and the kicks (address + every quadword, in order).
  These are `vu --example bench`'s checks (`examples/bench.rs:139-150`) minus `cycle`/`t`.
- **Corpora:**
  1. **The recordings** (`~/.cache/socom-vu/*.vu1rec`, 140,000 launches): `tests/native_replay.rs`,
     every launch run native from its recorded start. This is the port itself, so it is the
     primary hold.
  2. **Disc-wide, live:** `VU_NATIVE_CHECK=1` on the VU1 thread runs the interpreter beside
     the native code on a copy of the start and panics on the first difference. That needs a
     fixed `VuProf` (§1.6). Run it over the 34 maps × 4 yaws (49 s, measured above for the
     viewer sweep) and over `--play` on every mission with a `--full-pad` script (SEALs, so tags
     82/102/112 and 1656). Report the per-tag dispatch counts each run met.
  3. **`tests/threaded.rs` and `identity.sh check`** stay as they are. The product's output
     must be byte-identical to master's.
  4. **The fuzz, retargeted.** `VU_FUZZ_N` today runs random *programs* (`tests/fuzz.rs`);
     native code covers only the disc's program. A new `native_fuzz` keeps the disc's micro
     image and randomises what the program reads. It builds command lists from the table's tags
     (including the never-dispatched ones), random headers and vertex data in the shapes the
     unpacks give, random VFs/VIs/ACC/Q/P/MAC/CLIP and random raw bit patterns (exponent 255,
     denormals). It runs both with a step limit; an interpreter runaway must be a native refusal.
- **The coverage gate.** A table per tag records the dispatches seen on recordings, the viewer,
  missions and the fuzz. **A handler is "held" only when non-fuzz data has reached it.** Today
  tags 56/58/60/62/118/120/92-98/70 have never been reached. They need a recording that shows a
  shadow map (`m_flags & 0x8000`), a light map, a projected map or a light tint: the port's
  `PLAT_VU1_RECORD` on a mission where they occur, which nobody has found yet. Until then those
  handlers are fuzz-held only, and the docs say so.
- **The micro-image gate.** `load_micro` hashes the 1,957 pairs; anything but the r0001 image
  refuses (a `VuError`) with the hash.

---

## 4. Ordering, lanes, speedup, risks

### 4.1 Order

1. **Lane N0, infrastructure** (no microcode yet):
   - the native `VuState`/memory API and `Refusal`;
   - the oracle harness (§3: replay test, `VU_NATIVE_CHECK`, `native_fuzz`);
   - `plan_dump`, the micro-image gate and the §1.6 report fix.
   - **The cut-over shape:** a launch runs native only when every tag in its command list
     (pre-scanned from qw 340 up to the first 66) has a native handler. Otherwise it runs on the
     oracle interpreter **during the transition only**. That lets handlers land one at a time
     without splitting a launch's timing between two engines (the dispatch loop's 6 Sigs make a
     mid-launch handoff fragile).
2. **Lane N1, VU0.** 418 pairs, of which 7 entries / ~340 pairs are used. These are short
   straight-line programs (a cross product, a quaternion apply, a 4×4 transform, six slab tests)
   where the per-launch cost dominates (434 instructions for a 4-pair launch). It lands first
   because it is the smallest, it proves the method (FMAND timing at 89/94/114/120…, DIV→WAITQ,
   OPMULA/OPMSUB, state carried between entries 2 and 4) and it speeds up the simulation, which
   is ~70% VU0. Held by sim's record tests (collide, rayframe, body, aibody, play, ladder_disc,
   probe_bodies, hitbox, sight, follow_tick, plan) plus a VU0 native-vs-oracle fuzz.
3. **Lane N2, the VU1 clip path** (done, lane vu1clip: README's row; note tag 4 is 1058, tag 78 is 1092):
   tag 2 (1006-1048), 76/78 (1049, 1058), and subroutines
   1731, 1874, 1882, 1684 and 1510. That is 20-35% of mission pairs and 62% on the maps,
   including both unplannable starts and the subtlest timing (FMAND at 1900/1903, DIV before a
   branch at 1907/1914).
4. **Lane N3, the common pipeline** (done, lane vu1pipe: README's row; the entries 84/86/88 are 187/200/203,
   106/108/110 are 396/399/402, and 64 (813) joins 40's body at 754, so it and 100 (149) went with this lane):
   104 (+106/108/110/112), 8/10/12/14, 16/18/20/22, 40/42/44/46
   (752/847/859/863), 6, 84/86/88 + 24/26/28/30, 32/34/36/38, the pc-0 header and the dispatch
   loop. After this lane, M51 runs whole launches native.
5. **Lane N4, the rest** (done, lane vu1rest: README's row; 64 and 100 went to N3 beside tag 40; the passes tail
   into 752/847 through N3's handlers; 60/62 met live on M51 `--play`): the skinned mesh 82/102 + 1656, the map passes (48/50, 52/54, 114/116,
   64, 100), decals (70/72/4/80) and the never-dispatched tags, fuzz-held (§3).
6. **Lane N5, removal** (done, lane vu1final: README's row; the start copy and the list pre-scan left the product
   with it, the image cached by micro memory's write generation, a refusal a panic): the interpreter leaves the product build. CLAUDE.md's `vu` bullets and
   the README crate table are rewritten (the interpreter becomes "the oracle"). Final hold:
   `identity.sh check`, `tests/threaded.rs` over all 34 maps, and every recorded launch.

Lanes N2-N4 can run in parallel once N0 has landed, because they touch disjoint handler sets.
Each lane commits on its own branch (memory: lane work must be durable).

### 4.2 Expected speedup: not measured, estimated

- **The interpreter** costs ~60 host instructions a pair (README, lanes vujit4/5), ~9 ns a pair
  on the recordings, and ~16 ns under load in `--play`.
- **Native.** 15% of executed pairs are NOP/NOP (free) and 58% have a NOP upper. A typical FMAC
  is one `mulps`/`addps` plus the clamp test and the dest blend; a LQ/SQ is a masked index and a
  16-byte move; integer ops and branches are 1-3 instructions. With MAC computed only where it
  is read, and with no dispatch, Mop loop, Sig handling or ready array, **~8-15 host
  instructions a pair is a plausible average, i.e. 4-7× on VU1.** M51 `--play`'s ~70 ms of VU1
  a frame would become ~10-18 ms, and the GS thread would bind again.
- **VU0 launches** of 4-50 pairs: the fixed per-launch cost (434 instructions) mostly goes away,
  so ~5-10× on that part of the simulation.
- **Lane N1 is the first measurement.** It should report a callgrind count per launch against
  `vu --example tiny`/`bench`; lane N2 then reports b-mission's pairs.

### 4.3 Risks

- **Timing quirks.** The microcode relies on exact latencies: FMAND 1903 reads 1899's flags at
  exactly 4 pairs; WAITQ-less Q reads follow DIVs; VU0's box test pads NOPs to the flag delay.
  *Mitigation:* the facts come from the planner (`plan_dump`), not from reasoning, and the
  oracle compares every register.
- **Data-dependent control flow is everywhere:** the command list, vertex counts, clip outcomes
  by FMAND, and `jr vi06` tail calls. This is not a risk to native code; it is just Rust control
  flow. It does mean that only reached paths are held, hence the coverage gate.
- **Self-modifying micro memory: none.** It was measured above (one image everywhere, no MPG
  after start-up). The image gate makes any surprise a refusal.
- **Size.** 1,957 + 418 pairs, but 1,448 VU1 uppers are NOP, the hot set is ~620 pairs and the
  families come in 2-4 near-identical variants (tags two apart differ in a constant or an
  address). **Hand translation is realistic.** Roughly ~2-4k lines of Rust for VU1 and ~400 for
  VU0 is an estimate, not a measurement.
- **Runaways on unfilled memory.** CLAUDE.md's negative control ran to 2 M pairs and 5 GB.
  Native code needs the step budget from day one.
- **Uncovered handlers.** These are the shadow, light-map, projected and tint tags (see §3).

### 4.4 Translator or hand-written: what the repository's rules imply

- **The rules.** "Never commit game data — nothing off the disc, no dump, no decrypted overlay"
  (CLAUDE.md). README (lane vujit) describes the threaded-code choice as "plain Rust (wasm and
  phones run it; no code is generated from the disc's microcode at run time or at build time)".
- **A build-time translator** (`build.rs` reading the overlay from the disc into `OUT_DIR`) would
  never commit the output. But it needs the disc to *build*, so CI, wasm and any disc-less build
  break or must stub out the renderer, and it reverses that README property. **It is not
  necessary at this size.**
- **Recommended: hand-written per-handler Rust**, written the way the rest of the client is
  written from the decomp:
  - named for what it does (vectors, loops, the clip planes), not pair for pair;
  - with the timing decisions written in as comments citing the pair (`// 1903 reads 1899's
    MAC: 4 pairs`);
  - held bit for bit to the interpreter on the recordings, the viewer sweep and the fuzz.
  - The committed tools (`plan_dump`, the disassembler) are game-agnostic. Their output (the
    disassembly, the dump) stays local, like the recordings.
- **One question for the user before lane N1.** The microcode is not in the decomp: there is no
  `.vsm` or VU source in `decomp/` (grepped), and the public decomp holds no microcode. A
  hand-written Rust re-expression of it is the same kind of artefact as the client's Rust
  re-expression of the decomp's C++, in a PRIVATE repository. Confirm that is acceptable to
  commit. If it is not, the fallback is the build-time translator above (disc at build time,
  output never committed) with its loss of disc-less builds.
- **The interpreter does not have to go away as code:** it moves to test-only, and the README's
  threaded-code paragraph becomes history.

---

### Scratch artefacts (not in the repository; game-derived: never commit)

`~/.cache/tmp/vu1scope/` holds the following:

- `probe/`: the recording probe crate;
- `vucopy/`: the `vu` copy with `plan_dump`;
- `micro.dis`: the annotated VU1 disassembly;
- `cfg.py`, `ranges.py` and `permap.py`: the attribution scripts;
- `maps/`: the 136 per-map logs and coverage dumps;
- `*.counts`: per-pair counts per recording.

The build target is `~/.cache/tmp/vu1scope-target`.
