# socom2-rust-client

SOCOM II's client in Rust, written from the matching decomp (`../decomp`, public
DabDavis/socom2-decomp) and held to socom2-native-port's oracle (`../socom-port`, private). README.md
is the plan, the crate table and the status; keep it current. The project index is
`../CLAUDE.md` (the methodology there applies here: disc-wide, MP1 is the blind spot, a decoder
that cannot fail will lie).

- **PRIVATE repository** (DabDavis/socom2-rust-client) until the user says otherwise. Link no
  private repository from anything that may go public.
- Commit as `Winfro <164797966+DabDavis@users.noreply.github.com>` (the repo-local config; never
  a personal address). `.git/hooks/pre-commit` (local only: it spells out what it guards; eqoa-rust-client-vanilla's) refuses
  private strings, binaries and files over 2 MB. **Never commit game data** -- nothing off the
  disc, no dump, no decrypted overlay, no fixture cut from a game file; tests read the disc.
- Toolchain: rustup in `~/.cargo`. Build with `TMPDIR=$HOME/.cache/tmp` (`/tmp` is small).
- **A control switch lives for its lane only.** An env var that restores the old behaviour (or a
  deliberately wrong variant) to prove a fix mattered is run during the lane, its result written in
  the commit message, and the switch DELETED at merge -- only the default path stays. A negative
  control that a test in `crates/*/tests` (or a script in `crates/*/tools`) sets on purpose is a
  fixture and stays. (Lane switches deleted the 22 that had piled up; README's older rows still
  name them as history.)
- **The oracle is the reference, not the Go tools** (`go-zipper-tools` was written against MP1 and
  guesses: its ZAR TOC "layouts", its `i += 2` RDR pair walk). Read the decomp's function, write
  what it does -- including where it fails -- and add the op's comparison to `tests/oracle.rs`
  over the whole disc. If the oracle lacks an op, add it in socom-port's `modules/oracle.cpp`
  first (its header documents every op) and its Python check in `test/oracle_test.py`.
- Where the game reads memory the data does not describe, refuse (`None`) and say why in the
  doc comment; never invent a value. The traps met so far:
  - `zrdr_findtag` on a tag last in its array answers `&array[i + 1]`, the packed slot beyond
    (`Found::PastEnd`); the oracle can fault printing it, so it is not compared.
  - A `nofree` array aliases another array's items (`_resolveB` does not descend into it); a
    string or array slot reached twice by the resolve would be adjusted twice.
  - A ZAR's directory padding is the TAIL's own `padded` (0x10), not Open's argument; Open's
    `dir` is recorded, never checked. Without mode 0x20 the data is a buffer and `m_data_start`
    is 0.
  - The oracle's key path walk (ops 6, 7) takes the first key of each name, exactly;
    `CKey::FindKey` ignores case and skips deleted keys (size -1).
  - Ops 10 and 11 send Read's result AS the status word (no separate ok); a key not found sends
    the status alone.
  - CTexture::Read writes into the archive's buffer as it reads (`GetTextureSelectBlock_ver2`:
    the head quadword before the select zeroed, an end tag after it; the texture's own pointer
    in the select tag's last word, held as 0 here and masked in the oracle's). `FetchLIP` needs
    the data in a buffer (mode without 0x20): the game's cast is null otherwise.
  - A node the game MAKES rather than reads (a grid cell, the world, any copy) has flag bit 29
    (`m_mtx_is_identity`) as the allocator left it: `InitNodeParams` writes every flag but that
    one. 0 on the oracle's first world, set on some cells of the next -- `Node::unset` marks it
    and the comparison masks it. Run order matters to the oracle: the start-up's font library
    (autoload 0) is listed only until the first unload.
  - Visuals are shared between a model and its copies (`_Copy` hands plain visuals over by
    pointer): a hookup's views are the copies' too, and `DeleteVisual` recomputes the mesh flag
    only when no other node holds the visual (`Rc::strong_count`). The disc never exercises the
    second (no dropped visual in an instanced model).
  - An instance resolves only against models loaded EARLIER (`AddModel` follows `Create`), and a
    nested instance in a copy is made anew from ITS model (not copied from the child), the
    child's params over it; `m_list` gets the nested ones before the outer.
  - `CFileIO::Open` upper-cases and re-joins the path with `\\` (`MakeFileName`) before the
    package lookup, and falls back to the disc when the package has no such file.
  - `vu`: the port's VU interpreter runs under an MXCSR of round toward zero + FTZ + DAZ; Rust has
    no rounding-mode control, so `float.rs` rounds by hand in f64 (products exact, sums by TwoSum,
    quotients/roots settled exactly when they land on a single). `tests/float_hw.rs` holds it to
    the host's SSE unit with the MXCSR set. A run's end pc is the E bit's DELAY SLOT (the loop
    breaks before advancing): MSCNT resumes there. The EE writes VU1 data memory itself
    (zRndrInit's 0xCD fill), so a VIF-only model of VU memory is wrong without the recording's
    EEMEM records. An UNPACK V3's w reads one element past the code's data (the buffer's stale
    word): a VIF replay must start from the whole buffer.
- `texmgr` (op 16): **textures and palettes are shared between buffers** (a phase's B1 and B2 take the
  same libraries): an address is whichever buffer placed it last, and a select is rewritten in place
  -- one table of textures, buffers holding ids, the calls in the game's order. Op 16's commands
  persist on the oracle's world, and **op 15 after an op 16 signal sends the RELOCATED selects**
  (alone, op 15 sends Read's: no FIFO command runs in its prelude).
  - `Load(false)` with a chain already built only RELOCATES (no overflow test) and keeps the old
    chain's addresses; MakeChain tests overflow and skips what does not fit, UpdateTextureSelects does
    not -- past a skipped item the select and the load part (none on the disc so far: 0 "away").
  - A handle's `m_gsAddr` is the heap's until a Hookup or a signal writes it (the font's HUD buffers
    are added, never hooked up): `Tex::handle_gs` is an Option and refused only where read (mip
    parents to move).
  - Hookup is passed the library explicitly by LoadWorld, `m_assetLib` by Load(true); a texture's
    palette list order depends on whether an earlier buffer's Hookup already linked its palette (the
    font's second buffer lists palettes by texture, then the rest).
  - `CPipe::Flush` at LoadWorld's end empties both alpha buffers (lists, chain, packet storage): the
    phase-11 libraries' Add and Hookup leave only their side effects.
  - The shadow texture (`ShadowX_0`, CWorld's constructor, LoadGS with no pixels) has gsWords 0 (LoadGS
    returns the count, nothing stores it) and an unset `m_size`; its TEX0 is SetupSpecialTextures'.
  - dyntex.rdr is in each map's READERM.ZAR (MP1 `boundaries` 0.25, M51 0.24), which op 14's bare
    environment never registers: there TexBufParams stay the constructor's (0.2, 0.6, 0.4, 0.8). Op 20
    registers it as UpdateMissionArchive does (after the package); `gamez::world::dyntex_boundary`
    reads it, and `TEXMGR_MISSION=1` holds that path to the oracle: 34 maps, every buffer, chain and
    handle, op 17's 102 frames of loads. The viewer and the image test load as missions.
  - The oracle names a ref's data by the item whose buffer CONTAINS the pointer first: a second piece's
    `data + 0x80000` equals another texture's start in the same archive buffer.
  - The GS check must model the game's layout: odd-TBW indexed textures fold onto themselves, and
    items packed by gsWords overlap in swizzled blocks (a 32x64 PSMT8 writes blocks 0-3 and 8-11), so a
    later load overwrites part of an earlier one -- skipped by block, counted.
- `client` / `viewer` (the standalone frame). Its traps:
  - VU1's start-up is zRndrInit's EE fill (0xCD, not through VIF1) plus two DMA chains walked with
    TTE on (each tag's upper half = two VIF codes). Against op 15's snapshot only VIF1's `code`
    differs: the port's start-up FIFO kicks end with zSysFifoKick's pad (a cnt of 0 whose upper half
    is two NOPs). Harmless with `need` 0 -- explained, not masked.
  - A negative control that leaves VU1's memory unfilled makes the microcode RUN AWAY (2 M pairs a
    launch, packets piling up: a 5 GB test). Feed it group by group and stop at the first difference.
  - Host pointers in the VIF1 stream reach the GIF only as word 3 of a GIF tag with NREG <= 8 (the
    select's `this`): unread, so any consistent bases do. Measured by running every frame from two
    bases, not assumed.
  - The FIFO texture commands' packets (FIFO_Load/FIFO_Signal) are not texture-only: the empty GIF
    tag they DIRECT carries PRE with PRIM 0 -- it writes PRIM. They go through VIF1 at their places.
  - The selects a frame's packets carry are the texture manager's AFTER RenderWorld's signal of
    TexPhase[0][0] (`pkt::frame::Selects`, read by tex_block for refs and CopyTextureSelect); op 15
    has no signal, so its selects are Read's. The EE builds ahead of the GS reaching a signal: at
    steady state (the same placement each frame) old and new agree; a first frame could differ.
  - Textures absent (no manager): a TEX0 pointing into a frame buffer makes `render` write the
    buffer back per draw (~2 s a frame). `render`'s texture-overlap search ran per kick over every
    dirty buffer's drawn blocks (213 ms a frame on MP2): now cached per drawn version.
  - The world buffer's chain is sent again every frame (CCoreState::Tick's FIFO_Load), bumping every
    texture block's generation: `gs::Gs::texture` keeps a hash of the source blocks' bytes so the
    same bytes are not decoded again.
  - The window shows the GPU's colour buffer in place (`GpuGs::drawn_color`, rounded as a
    write-back); `--shot` syncs and reads memory out as frames.c does. MP1 is a night map in heavy
    fog (FOGCOL ~0x20/0x23/0x28): a dark frame there is the map, not a bug -- check M51/MP2/M62.
- The picture (op 19, `client/tests/image.rs`) -- the port's own GS drawing the same frames. Its traps:
  - **Where the port and the viewer draw the same odd thing, ask the data before calling it a bug or
    fog.** M62's grey vertical slabs are `landmark_trees` (a landmark: its visual takes treeshrub,
    treeline, rockbed, ground, ground_grass) drawn with `ground.tif` under the landmark fog; MP9's flat
    green is the clear in MP9's fog colour (0.416, 0.435, 0.294 -> 0x6a/0x6f/0x4b; fog near 20, far
    900): straight down from the default camera's x, z nothing is drawn at any height -- that camera
    (the atoms' centre less 300, 300) stands where MP9 has no ground; over the centre the ground draws.
    Both are the game's output for those cameras (the port agrees byte for byte), not a defect.
    `examples/probe.rs` names the kick and node behind a pixel.
  - **Selects the EE COPIES race the GS** (`CopyTextureSelect`: the detail layers, the specular map):
    a texture in two buffers (the world buffer and the alpha buffer's frame list) has its select
    rewritten by each buffer's signal, and the copy takes whichever ran last. Op 19 can feed the port's
    kicks after the frame is built (the GS a frame behind: the frame-start signal unserviced when the
    EE copies -- MP2's deck detail sampled the alpha buffer's place, 0x3902, overwritten by then: a
    speckled floor, 37% exact) or drain its MFIFO live (flag 2: every signal before the EE builds on --
    this side's order, exact on all 34 maps). The console sits between; zVid_Swap's sceGsSyncPath
    drains the last frame first and the GS reaches the frame-start signal after the camera block, so
    live is the likely picture. The test runs live.
  - **The oracle's boot skipped the loader's `sceGsResetGraph(0, 1, 2, 0)`**: libgraph's static kept
    frame mode, so zVid_Swap's DISPLAY2 had DH 895, not 447 (fixed in the port's main.c).
  - **TexBufParams is a static**: doSetupBuffers overwrites it only from a dyntex.rdr with `boundaries`
    (most MP maps 0.25, the SP maps and MP5/MP12/MP61/MP64/MP82 0.24, MP11 0.205; M81 has none), so
    a map without one keeps the LAST map's (M81 after M73 took 0.24 on the oracle: this side's `None`
    differed until texmgr's `TEXMGR_MISSION=1` run carried it, as the viewer does). A fresh oracle per
    map keeps the constructor's.
  - `PLAT_GS=1` in a standing oracle draws everything from the start-up on; op 19 wants a freshly
    loaded world (its prelude queues the world buffer's load at command index 0, where LoadWorld's
    CPipe::Flush left both indices) and `PLAT_VSYNC_HZ=0` (zVid_Swap waits a VBlank).
  - zVid_Swap's zSysFifoEnable spins while VIF1's channel runs: the tick's zSysFifoEnd (its END tag)
    stops it -- call it first, as CCoreState::Tick does.
- **The front end** (`ui`, ops 21-24; README's rows). Its traps:
  - The disc ships one locale, STATES; the port's `GetLanguage()` answers it (0). The tables'
    `m_last` caches cross tables (CStringTables::Find(id) answers the last entry found when the id
    matches, whatever its table): harmless while the tables' ids do not overlap (UIMn 1-1441, UIMPX
    2100+, UIX 2201+, HUDC 60000+).
  - C2DString's packet writer leaves words unwritten (UV's upper pair, the first corner's Z and
    ADC, the halves above X and Y, the cnt tag's address): the scratchpad's history -- build in a
    `pkt::spr::Spr` shared with everything else the frame kicks, never in fresh memory.
  - `s_prim` is c2dstring.cpp's static: the first transparent string's flush ORs alpha blending in
    FOR GOOD (`string::Statics`); the constructor makes every string transparent, so 0x15E is the
    steady state, 0x11E only before the first.
  - A newline steps down by the string's `GetSpacing` slot: C2DString's answers 0.0 (OVL1 0x1FE1A0,
    an automatched draft in decomp/src/auto), CRenderableString's its height at +0xBC (`Str::spacing`).
    The HUD's two row offsets (`s_yoffset0/1`, 0 in the front end) are passed in `Screen`.
  - The oracle's start-up does not run CMission::Init: op 22 registers its reader archives
    (run/ui and run's readerc.zar) before reading fonts.rdr. A face's texture no loaded library
    holds is a null handle with height 0 (font_titlebar_01's texture lives in the ui libraries).
  - The port's front end is NOT field-deterministic before the main menu (the memory card's
    thread: dlgMenu at field 752, 756 or 757 across runs); after it, on `PLAT_PAD_FIELDS=1`, the
    screens arrive at the same fields. Record windows inside a screen's steady state.
  - The menu's images (op 27): the relocator's `Load(true)` hooks up with NO library (its buffers'
    `m_assetLib` is never set) and clears its list after the send; a texture bigger than texture
    memory less 1 MB (278,528 bytes) goes to buffer 0/1 alternately, any other to buffer 2. A
    texture of 512 KB or more makes MakeChain read 16 bytes past its pixels (the second ref at
    +0x80000): the chain is compared, its GIF stream not. `SetTrans(128)` leaves an image blended
    (its two tests: the second puts back what the first drops). Libraries the menu loads after
    LoadWorld are added to `texmgr` with `add_lib` and `hookup_lib` (zui.cpp's HookupLib: a stack
    buffer hooked up with no library, then dropped).
  - Oracle op numbers 25 and 26 are the characters lane's: the front end's go on from 27.
  - The menu's tree (`ui::menu`): an object's CHILDOF is searched (`FindChild(name, true)`, exact
    names, children before subtrees) AS IT IS ADDED -- a name made later finds nothing and the
    object goes under the backplane (63 objects on the disc). Its place is its node's matrix under
    its parents' (the foreplane at zVid.maxZ - 1 = 65534: a string's depth is `(int)p.z`).
  - During the UI walk `m_renderingUi` is `m_simpletrans` (0x711): a translucent 2D visual is drawn
    at once, never deferred to the alpha list; RenderVisual's VU lights packet (NodeSetup,
    0x3B6B20) still goes before each node's first visual -- VIF1 to VU1, not modelled, not PATH2.
  - `m_buttons` is every CONTROLS object, images and texts included, and C2D's constructor lets
    each take input (a TEXT's LoadSpec clears it): dlgSelectRank's first "button" is an image. The
    focus a screen shows is mostly a script's (ActivateButton), not LoadFromDesign's.
  - A button's states: the C2DButton's `m_pressed` is the spec's ACTIVE (the focus, SetActive) and
    its `m_active` the spec's PRESSED (Slot27, 0.2 s) -- LoadSpec swaps them. A caption's alpha is
    100 (SetCaptionStyle); a glowing one and a pulsing image ride their Tick (refused unticked).
  - ZAnim command ids are `(set << 8) | place`: AddCmd splits "ui::UI_COMMAND" at `::` into the ui
    set, so the UI command is 0x101 (0x102 the app's), not core 0x3B; core ids from 0x3B are other
    systems' (0x3D, which names the scripts' valves -- MenuButtonChanged -- unread). A condition's UI command sits inside its IF's EXPRESSION, and a
    parsed UI command's verb index names nothing (the trace prints `?`).
- **The executor** (`ui::exec`, `ui::fe`; README's rows). Its traps:
  - **The port's dT is wall-clock** (hw.c's T0 counts host time; ~0.1 s a frame with VU1 on), so the
    replay takes each frame's dT and pad from the record (`[fe] F`), never a nominal 1/60. CGameMenu
    clamps the scheduler's dT to 0.05; `m_900` (SuspendMenuInput) counts the raw one.
  - Commands write their own records (a WAIT's count, a UI command's type cached at +0xA, a from-to's
    velocity): run them on the anim's sequence bytes, pc an offset into them. An IF's EXPRESSION is
    inside the IF's record (`CmdNext(8)`), its operands ticked through CmdTick (the trace lists them).
  - `zanim_cmd_nodetest` is MODE at 4, NODE at 6 (OBJECT_ACTIVE_STATE, NODE_ACTIVE): read the other
    way the trace still agrees and the main menu draws LoadGameBack.
  - A 2D command whose node is missing falls to RunUICommand with no name: type 232, which reads
    UICommandTable[232] past the table's 208 and finds no record: done (the port's `?(NA) -> done`).
  - The port's films end at once (sceMpegIsEnd 1): a film background is RUNNING after LoadFromDesign
    and TickMPEG fires ONMPEGEND the next frame, every frame when it loops. The real console differs.
  - IMAGEs (CPlainBmp's constructor) and CRenderableString's kin (TELETYPE, ...) take no input: the
    focus a screen opens on is its first BUTTON, whose ONACTIVATE runs (C2DButton::SetActive).
  - The fade waits on the fader's `GetTrans() == 128`, which C2DVisual::Render sets from the node's
    opacity during the frame's UI walk: `Frontend::render` after every tick, as CMenuState::Tick.
  - `mc_changed_slot` is what MemCard::HasChanged leaves in a slot it does not write (141, 37616 on
    the port's run: its stack): copied from the record, not compared.
  - The menu stack is LIFO (`m_top`): a frame's ActivateButton/EnableButton/DisableButton run in
    reverse order of their pushes; SWITCHMENU (2) returns from the tick at once.
  - **The briefing sets the mission twice** (the cinematic's SetFirstMission, then CallSetMission):
    the second PreOpen's `CCharacterType::Create` answers 0 for the custom types already there and
    CreateCustomCharTypes writes through that null pointer (the image's low memory; the port goes
    on). The types are kept as they are (`equip::Loadouts::create_custom`); the record agrees.
  - **ON_TTY_DONE comes from a teletype's typing** (`ui::tty`: CTeleType::Tick, its word wrap, #N,
    #P, and `finish`): the briefing sets a TTY to " " and the event fires a frame later. The measure
    is C2DString's (UpdatePos; AddCharacter's `m_length += (int)m_length + advance` is SOCOM 1's
    and harmless, every reader measures again), so the front end needs the faces and UIMn
    (TranslateString) even with nothing drawn.
  - The run's first screen is CMenuState::Init's load: its scripts tick in the SAME frame (a
    SwitchMenu's load does not). Its first record frame lists every valve made since start-up:
    global_valves.rdr, CMission::Init's (UiCharLocked, mission_*, nofade), StartEngine's
    R_NAME_SIZE/MAX_CHAT_TEXT_LENGTH are made here, and so are NumMultiMissions (missionlist.rdr's
    newest multiplayer missions: `num_multi_missions`, 22) and NETCNF_REQUIRED (CZNetwork's
    constructor's 1). **lodLevel is not a tuner's**: zVid_Swap's SetDynamicLOD rates every frame's
    `zVid.procTime` (host wall-clock in the port) into it -- rate >= 40/38/36/34 fps gives 1/25/50/75,
    else 100 (the image's tables). The record prints procTime on each `[fe] F` line; the change
    shows in the NEXT frame's valves (`Frontend::dynamic_lod`); only the boot frame's value (the
    swaps before the menu) is taken from the record. No script reads it.
  - **rec5's Seal3Name divergence was two port layout bugs, not front-end logic** (Rust was right):
    (1) a restated CUIVariable (`: _zrdr` alone) read its value 8 bytes off -- zui.h's is `: _zrdr,
    UIVarMixin` and Itanium puts the polymorphic mixin first (decomp `Z_UIVAR_BASES`, d44124c5, seven
    restatements); (2) Itanium reused UIParsedCmd's tail padding, so UICompareValuesCmd's fields sat at
    0xe, not MW's 0x10, and read the disc's compiled record two bytes early (decomp e387becc names the
    padding under Z_PORT). Port records made before both commits are wrong from that compare on.
  - **The equipment choosers** (`equip::Choose`, ChoosePrimary/Secondary/Equip1-3): the callers'
    NextPickBesides passes a PICK as the list index (EQUIP_NONE 255 starts the walk at 0) -- written
    as the game has it. `ChooseSlotForCharacter` reads `weapons[slot]` before testing slot -1, and
    the walks loop forever with no candidate: refused. SetupCharacterWeapon on an item the list does
    not know (EQUIP_NONE/END) keeps the old ammunition and counts. data_003DD060 (the saved picks,
    `.a`/`.b`) starts EQUIP_NONE.
  - **Records are shared: name yours** (`~/.cache/socom-fe/<lane>-recN`). fe_record.sh truncates
    OUT/run.log and deletes OUT/mc: two lanes on one name corrupt each other's run (it happened).
  - The memory cards are by port (`MC_ChPort`): fe_record.sh gives port 0 a fresh card and port 1
    none; `find_a_memcard` tries both. A card handler past the presence tests on an empty port is
    refused.
  - A design's `LIBRARIES UIVAR name` is the UI variable's string (mission.rdr's `UiVars`:
    EQUIPMENT_LIBRARY for dlg_equipment_main): `Design::load_with`; op 24 has no UI variables.
- **The LAN front end** (`ui::lan`, `ui::listbox`; lane n7, README's row). Its traps:
  - A RADIOSTRIP and a CHECKBOX are C2DButton subclasses (`Menu::is_subbutton`): SetActive runs their
    ONACTIVATE. The strip's FIRST Tick (LoadSpec's `m_444`) shows the choice and presses it -- the chosen
    box's ONCHECK runs then (dlgNetLogin's OpenCardOne), at the end of the frame after the load.
  - A list box is rebuilt by `CUIVariable::UpdateDependents`: every Set of a watched variable (`Scene::set_list`,
    `var_changed`) remakes its rows and runs its event-46 actions; set a list variable any other way and the box
    never hears of it. HandlePad's action walk reads `pad->m_state[Event]` for codes past 16 (CPad's padding and
    pressure floats): never a parsed state but UP (refused).
  - The software keyboard is the player's text entry: `lan::SkbEvent`s are the caller's (the replay's from the
    record's variable and `skb_done`); while it shows it takes the pad.
  - The network's answers the commands wait on are `lan::NetAnswer`s, given per frame (InitNetwork's link: the
    port's IOP stand-in timing; the valve is set the call BEFORE the one that answers done).
  - The port is x86: `(int)(1.0f / 0.0f)` is 0x80000000, so a VCLOCK record's procTime 0 keeps lodLevel 100.
  - (lane n8) `CUIVariable::Set(rdr)` tells no watcher when the value is `zrdr_equal` -- and two EMPTY arrays are never
    equal (`n && n == count`): a refresh over the same one game runs no list event 46, over an empty list it does.
  - (lane n8) The net game is not made by HostLANGame: CMission::Init's `new CZNetGame` Initializes it at boot (its
    valves -- aiteam_00/08 -- are in the boot frame's list); CreateNetGame only Initializes it again.
  - (lane n8) dlgCreateGame's SetMission(NONE) has no mission.rdr: PreOpen reads a null rdr (no valves, no UI
    variables, no custom types, the default names still emptied) and leaves DBNAME "NONE".
  - (lane n8) The network's events reach the menus at RT's read or the handler's entry, not at the datagram's
    arrival line: a game info at `call sceBInetRecvFrom(..) -> 414` (a frame after its `in` line), the Game Signal at
    `msg in Game Signal`, the net time (`zNetGetTime` is `m_net_time`, the frame's DME update) before the menus.
  - (lane n9) The session's events come from the datagrams (`replay::run_keyed`: `net::recv::Feed` with OVL2's keys,
    events at RT's reads); a DME callback's input is DME's client table (`Receiver::clients`, `my_state`), our own
    client index and state learned from what we send. `zNetGetMyGameClientIndex` is the network's
    (`NetAnswer::MyClient`): a joiner left at 0 takes the host's persona for its own.
  - (lane n9) UpdatePersonaLists puts the TERRORISTS into BSEALLISTVAR and the SEALs into BTERRLISTVAR (the game's
    own crossing: `m_uiv_SealList->Set(&terrs)`). CZNetGame's `m_124` (the game object's byte 0x20) is never written
    before a round's end: the port's heap (0xdc), not compared.
  - (lane n9) `SuspendMenuInput` is the MENU's `m_900`: CGameMenu::Clear zeroes it, so a switch ends it (join_game's 60 s
    outlived its screen here and swallowed the ready press).
  - (lane n10) **A networked PreOpen makes the custom types another way**: `theNetwork.m_bNetwork` takes
    `CreateCustomCharTypes(rdr)` (OVL1 0x2AF8C0), not the vehicle rdr's -- each `UiVehicles` Name through
    chartype.rdr's navyseals, terrorists, escortees groups (`RdrFetch_CharacterType`; chartype.rdr is in the MAP's
    readerm.zar, not readerc.zar), the weapons NOT padded. mp51's vehicles.rdr names only `player`.
  - (lane n10) The live harness steps the front end per frame and the virtual LAN per field: a frame's sends go out at
    the field after its first (`frames[i-1].field + 1`), so receive the port's list for that field, run the frame, then
    send. A frame inside DME's blocking connect spins many fields: exchange through its last datagram first (the
    menus send nothing there). RT's reads are the socket's queue in arrival order (the record's `call
    sceBInetRecvFrom` instants).
  - (lane n12) **A frame's `[net]` lines run up to its F line**: the F line prints at the frame's START, so `parse`'s
    frame i holds the update at `frames[i-1].field` (its reads, callbacks, field pass) and the arrivals at its closing
    vertical blank (read by the next frame). A console's sends during field F-1 reach the wire at F: the live harness
    answers field F with the events before F -- so a frame's update runs on the send side only after the frame -- and
    exchanges only through the last datagram the frame READS. What the update's callbacks hand the network
    (`Lan::sent_in_update` of `sent`) reaches DME before the update's object pass, the menus' after it.
  - (lane n12) `CZNetGame::m_cd` (0xcd) is written by neither the constructor nor Initialize: the allocation's
    (`lan::CD_HEAP`, nonzero on the port: gdb has RemoteGameCreationCallback call `func_002C2D50(0)`). So a joiner's
    persona keeps 0 at 0x43 (the round count), not -1, until UISetMenuState.
  - (lane n12) Every object's LoadSpec Adds its spec's UIVAR (`CDlgObjSpec::GetUIVar`, inlined), not only a list
    box's: dlgNetLogin's SOP1-5/TAUNT1-5 texts make the blather's PERSISTENT MPLOCALSOP1-5/MPTAUNTMSG1-5.
  - (lane n12) The session master is the end that RECEIVES a connection's first key (`client::Client::host`): its
    `zNetJoin` ran alone (state 5, nValue 1, blocks from 0, rt_p2p's nTag 1). A peer's tag != 0 while joined is
    answered with a ClientUpdate (`func_0061D9B8`) -- the master's second at 7801. NetClientJoins' field_00 is
    `CurrentNetTime` (`data_00676698`), so a client joins once.
  - (lane n13) **The port's virtual clock is fields + main-thread reads + spins, nothing else** (`net::clock`; socom-port's
    `PLAT_NET_CLOCK` proves it interval by interval): a field 16,683,333 ns, each main-thread timer or COP0 read 1 us
    (another thread's reads do not move it on the virtual LAN), each `z_ee_spin_wait` turn 100 us, each field the alarm
    sleep passes. RT's stamp keeps 32-bit Count differences: a gap over 14.6 s between two reads LOSES whole wraps (the
    joiner's first net time is 3415 ms 61 s after RT's base: 4 wraps lost) -- model every read after a long gap.
  - (lane n13) DME's tNow is the SECOND of NetUpdate's four `rt_time_get_local` reads, not the last read before
    NetGetTime (that one is a few us later and crosses a ms boundary every ~300 updates). The first update's net time
    IS its local time (`data_006511C0` starts 0); the joiner's is set outright at JoinAccept and by the master's ping
    answers (`NetTime::master_ping`).
  - (lane n13) A record replays only on its binary: a new port build moves the host pointers and heap words in the bytes
    DME never writes (ClientUpdate's pads, FullUpdate's head padding) -- prove a port trace neutral against a run of
    the SAME build without its switch, and keep the environment's length (swap a same-length variable).
  - (lane n13) On the host the game object (index 0, ftsNetworkGameInit's) precedes the persona: CreateLocalPersona's
    objects are 1 and 2 (the persona's m_c 2), made at dlgGameLobby's entry and stamped with THAT update's net time,
    long before their first full update.
  - (lane n14) **Every main-thread read between two tNows is a microsecond: count them all** (`net::census`,
    `ui::netclock`). A lobby update and its frame are: the scheduler's two EE timer reads a task VISITED (removed tasks
    too: `Zanim::sched_visits`), zVid_Swap's pair, NetUpdate's L1, the receive (a datagram read one metric update,
    a voice datagram one RT read more and two of the voice library's), the per-update metric query (from the update
    that first reads a datagram), tNow, L3, L4, NetGetTime's; the menus' unconnected sends one metric update each; the
    metric re-starts (one read) at the first check more than 1000 ms of RT's time after its last start -- RT's own
    arithmetic decides it. A single missed read moves every later tNow by 1 us (a ms boundary every few hundred
    updates).
  - (lane n14) **CGameMenu::Clear ends with `zUIScheduler.ClearFreeList(true)`**: the stopped scripts' flagged tasks
    are erased there, never visited (`Zanim::drop_removed`). Behaviour was the same before, the clock was not: 3 and 4
    extra visits at the switches.
  - (lane n14) The census record's reads come by NET interval (between NetGetTime reads), the model's by tNow: an
    update whose work after tNow is not 3 reads (rt_udp's flush in the object pass, a ping) moves its reads into the
    next interval -- carry the record's `after` across a taken update, never assume 3.
  - (lane n14) DME's seed is `func_00616820`'s `setNewSeed(tNow)` at the read after the boot's 61 s gap: `rt_time_start`
    writes an RT_TIME over the `unsigned int` (the seed is the stamp's seconds), then the stamp, the "hh:mm:ss" string
    off the msecs clock, `z_ee_seed_word` at word 10. The connecting end then draws its RC key (16), the session id, a
    word not on the wire and the first reliable sequence; the accepting end that word, the sequence, then the key.
    The RSA key pair's draws are NOT these: they are the boot's (field 5, `lintRandomize`'s fixed seed 0x2EB3AE77).
  - (lane n14) DME's field pass goes by object INDEX: an own object below a record-driven one (the host's persona 1
    after its game object 0) is passed after it, not at the update's first `field out` (n13's 9576 "one update early").
  - (lane n15) **RT reads a datagram at the first DME update at or after its arrival field**; the updates are the
    frames' starts and, inside a frame that spins fields in one call (DME's blocking connect), every field but the
    frame's last. Both qck7 records: every read, and the send side's event order through the front end unchanged with
    the reads placed before the first line at or after their update (the `out` lines aside).
  - (lane n15) **A ClientUpdate's pads and its name's bytes past the NUL are the port's host stack and heap**: the same
    binary and mode gave them two ways (lane n14's host run against two of n15's: its `[ms] C` heap word already
    differed at field 0, the caller's environment moving the host's layout). Compare live runs with `net`'s `netcmp`
    (every `Pad` and every `Str` past its NUL masked, the rest field by field), not `cmp`.
  - (lane n16) **A connected update's receive runs BEFORE rt_p2p's flush**: the voice library's endpoint polls the shared
    channel first (`func_0061BC68` -> `func_00643878`), so a reliable read's ack is queued before the tick's flush and goes
    in the same update; DME's answers at rt_p2p's poll come after that flush and usually find the 30 ms gate shut (they go
    at the next update's flush). The flush reads `tLastSend`'s age even when it stops; every send is `rt_comm_send_to`'s
    metric read, `tSent`'s start when its sequence is the awaited one (an unreliable one's is 0: with nothing awaited it
    starts `tSent` too), a reliable one's own start, then `tLastSend`'s stamp (`net::rtconn`).
  - (lane n16) The key exchange's datagram (80 bytes, `0x408000`) is not `func_00641490`'s: no `tLastRecv` stamp.
    (Corrected by lane n19: its retransmit age IS read by every open flush -- the accepting end's key, queued by
    `func_0063FA28` directly (no awaited sequence), is resent at 2 x RTO: the host's 7372, then 7492.) An ack's payload is sealed: on one connection it acks the oldest reliable
    datagram not yet acked.
  - (lane n16) **JoinAccept's NetResetTime strands DME's ping timer** (`data_00651184`, net time) in the old clock: the
    joiner's first round after the join is 306 fields later, not 180. Learn the timer from the first round after a jump.
  - (lane n16) A blocking wait restarts RT's metric every second inside one update interval: place the restarts when due,
    never at the interval's tNow, or the next made restart lands one update late.
  - (lane n17) **lintRandomize XORs its draws into the LINT it is given** (`p->d[i] ^= randomMT()` below the top word):
    the boot's first prime is drawn over RSAGenerateKeyPair's stack LINT (zero on the port), the second over the FIRST
    PRIME (the C copies p to q and draws p again). And the game's **LucasTest is not a primality test**: it passes only
    when 3^((n-1)/2) is not 1 and squares to 1 -- a prime where 3 is a residue is refused (instance 1 takes 24 draws,
    not 16). A textbook search gives other keys (`net::lint`; both controls bite).
  - (lane n17) **RT joins a payload only to an unsent message not yet SEALED** (`func_0063E928`: `!(nType & 0x80)`;
    the flush seals before `rt_comm_send_to`) and the flush sends only a message whose header length is its data's.
    The joiner's 7803 sends the ClientUpdate+persona and the blather's second full update as TWO datagrams though
    they would fit one: the model (lengths 0) joins them -- why they are apart is not settled (the census hides a
    queue's gate read in `rt_time_elapsed_msecs`; no queue site shows at 7801 or 7803).
  - (lane n18) **RT's `nMaxPacket` is 512, not 1438**: DME's `func_00616C98` opens rt_p2p with `field_08 = 512`, which
    becomes rt_udp's `nMaxPacket` (rt_udp.c:373's 1438 is only the default for 0) -- that settles 7803 (144 + 498). No
    datagram of the records is longer than 525 bytes. With 1438 the Sender's object pass joined the calls' datagram and
    hid that it was queued BEHIND the update's acks (the host's 7800): a join can mask an ordering bug.
  - (lane n18) **The census's tNow is NetUpdate's second local read -- unless DME reads the clock between L1 and tNow**:
    the master's NewClient (`func_0061FE18`) sends three pings at rt_p2p's poll, each `NetSendMessage` then `nSent`'s
    local read (the host's 7795: n 7, the census 15 us early). `ui::netclock::record_tnow` skips them.
  - (lane n18) **`zNetSendApplicationMessage(.., now=false)` only queues** (CZNetwork's `m_message_list`): `zNetUpdate`
    hands the list to DME at its START, before NetUpdate's L1 -- the host's 7505 sends before L1.
  - (lane n18) **DME's 3 s round timer (`data_00651184`) moves at every round while the world is joined, pings or not**,
    and JoinAccept's reset leaves it in the old clock. The host's starts inside NetHostPeerToPeer's own DME updates
    (no `time net` line: field 5728's two `[clock] update`s): from the next timed update it is one round late. A
    request's own time field is the round's time (a blocking wait's updates print no `time net`).
  - (lane n19) **The connection's state changes RT's reads per update**: in state 12 `func_0063F3A8`'s keep-alive check
    and `func_0063F4C8`'s `tLastRecv` check each read; in 8/9 (the key exchange: the accepting end from
    `func_00640EA0`) only the second; the key's ack (`func_00641308`) makes 11, which the same tick's switch makes 12
    with no read. Before DME is up the model now runs the connection (`RtConn::state`, `Ev::key_later`).
  - (lane n21) **A SEAL starts at full health, killer 255, kind -1** (the body's set-up, seal.cpp:1030-1048): an object
    fed zeros before the record's first `Hp` line sent the joiner a dead SEAL (health bytes 0). `TraceFeed::new` starts
    there. And the SEAL's **first update after the spawn reads the teleport's exact matrix** (facing (-0, -0, -1):
    heading `0x8001`), every later one the quaternion's (+0: `0x7fff`) -- the record sends the change one update later.
  - (lane n21) `ui` cannot depend on `lan` (lan depends on ui): `vlan_join` takes it as a dev-dependency (examples only).
  - (lane n21) The viewer's `--pad-rec` insists on the record's PickVariant draws (`PLAT_RAND_TRACE`); the LAN pairs carry
    none -- `PADREC_DRAWS=0` runs the live stream (said in the comment, never read until this lane).
  - (lane n22) **The Sender sends on the record's schedule, and a diverged send with nothing made went out as the
    RECORD's datagram** -- harmless while the record is what is played, a leak once this side plays its own SEAL (the
    record host's places reached the port joiner). `Sender::play` sends nothing there.
  - (lane n22) A LAN round's player is not M51's id 2 (the host's 3, the joiner's 102: `PADREC_PLAYER_ID`), and its
    weapon state follows m_targetSum -- the other SEAL coming into view raises it (both sides of the contact pair at
    743/785): the viewer's player has no sightings of a remote SEAL (a stand-in 0).
  - (lane n23) **The harness's reads come by two paths**: the front end's by the rule (`ups`, the sread loop) and past
    it the record's `Recv` events handed to `Sender::event` -- a tap on only the first saw 130 of 238 datagrams and never
    the port's SEAL (`Live::take_in` on both). `cargo build -p viewer --example X` builds only the example: the viewer
    binary stays stale (a run that looks like the change did nothing).
  - (lane n24) **An MP map's mission data is RUN/MP/<MAP>/, not RUN/SP/** (`run_dir`): the viewer's `run/sp/` everywhere had
    the free loop -- script, target lists, sightings -- never start on an MP map ("the target lists not set up"); MP2's
    MZANIM.ZAR is in its package. MP1 was never the blind spot here: every SP-only path is.
  - (lane n24) **A LAN round's team masks are the personas'** (TEAM_TERRORISTS 0x40000001, TEAM_SEALS 0x80000100: a persona
    object's first word; the `[sn] E` lines agree), not the census's campaign mask -- and NOT the SealState's `m_c` (0x8001 /
    0xC001 on ctc2, though the decomp's update names it SetTeamMask): those share bits, the real masks do not. Open: why.
  - (lane n24) The record's `[sn] P b` lines carry each sensor ray the player asks (tail = its head, tip = the target's neck):
    the way to check the sightings' inputs when the player's visibility itself is not traced (`[ai] V` is AI-only).
  - (lane n25) **Every input a LAN record's remote SEAL needs is already in `lan::seal::Remote`** (held whole to the S lines
    by tests/seal.rs): the viewer's stand-ins (the player's pose as its neck, weight 0) cost 4 of the 5 m_targetSum changes
    and 776 weapon-state ticks. Look for the held model before standing a value in. ctc1/ctc2's "contact at 915" was never
    the SEALs' contact: the remote is 255 units away there (the record's own `[ai] C` targets).
  - (lane n26) **A camera that parts by a few ten-thousandths is a missing effect, not drift**: ctc2's 914 was MP2's camera
    sway (camera_jiggle on `camera_effects`, named directly on MP maps -- a node ref with no parent: the database), and
    the player's wall step reads the camera's CheckDIShoot aim. Check the record's `Ac` matrix row by row before suspecting
    the walk.
  - (lane n26) **IsRemote() arms**: a remote SEAL is not an AI, so it falls into the player's paths -- each `IsAi` test in
    the body needs its `IsRemote` sibling checked in the decomp (PitchAnim's aim-point arm: `!IsRemote()`). sim's `aipose`
    staged run on a traced remote (`PLAT_POSE_TRACE=2 PLAT_POSE_IDS=<id>`, `SOCOM_AIPOSE_RECS`/`IDS`) finds the stage.
  - (lane n27) **A target SEAL off screen is posed from the RAW keyframes**: UpdateLODFlags clears `m_interpolate_animations`
    on a target not `Rendered(2)` (1.15 quaternions, 8.8 positions: a w of 32767/32768 in a pose line is the tell). So a SEAL
    another side draws must be a world child here (`client::seals::place`) for the render to stamp. And **`Rendered(2)` is
    the last TWO renders** (CCoreState::Tick: scheduler, zVid_Swap's frameNumber++, then RenderWorld -- a render stamps the
    number the next tick reads). PLAT_RAND_TRACE=2's draw lines end in the value (`ra0 ra1 ra2 w<n> value`): read the LAST word.
  - (lane n28) **A LAN record traces EVERY SEAL's PickVariant draws inside the player's brackets** (PLAT_RAND_TRACE=2's
    `w<id + 1>`): filter by the SEAL's own id, or the joiner's player takes the remote's draws. The joiner's own SEAL is made
    as the record made it (`follow::lan_own_seal`: type and items off its own out FullUpdate), not the map's default kit (a
    live run of master's viewer without it or `PADREC_LOADOUT` panicked in its VU1 thread, pipeline.rs:775: not chased). vlan_join's
    `RemoteSink` is numbered by the FRAME that reads it (called at `time net`): frame k's tick sees the update that ended k - 1.
  - (lane n29) **The live harness and the viewer wait on each other**: the remote SEAL's state numbered k + 1 is sent only after
    this side's tick k, so a read at a frame's START must stop at the state numbered k (`VlanRemote::obj(k, false)`); waiting
    past k there hangs both threads at frame 1 (jvn4/jvn5: gdb shows the --vlan closure and `run_sender`'s SealSrc).
  - (lane n29) **RT's stamps go through ONE Rt in clock order**: converted from the boot's alone, the 14.6 s wraps are lost
    (`net::rtconn`'s silence read 8,446 ms at 16436). A connection silent past 30 s closes at the update that reads it:
    ctc4/1's leave is 16856, the record's `[ai] o .. ffffffff` and Channel Status out in that update.
  - (lane n29) **After the leave there is no connection**: the new master's game object (`Sender::create_unconnected`) is
    taken whole by the next update with no one to send it to, and only the record's `field out` lines check it -- the
    winner's field 9 at 16862 is the 50 ms rate from that pass (16858), not a frame's delay. `cargo build -p ui --examples
    -p viewer` builds NO viewer binary (`--examples` selects targets for every -p): build `-p viewer` alone, check its time.
  - (lane n30) **A spawn placed from a matrix must leave the matrix on the node**: `teleport_place` gives only the position
    and quaternion, and a heading read from the quaternion is 0x7fff where the node's exact (-0, -0, -1) row gives 0x8001
    (the host's 11396/11397 DIVERGED of n23-n29). Set `Player::node_m` from the spawn; the next PrePostTick clears it.
    And **a live run that dies without a word may be the DISK**: jvn8's log stopped at 16,384 bytes with /home at 100%
    (`df -h /home` first; every live run's port log is ~800 MB).
  - (lane n31) **vlan_join moves a field as the port does: its list out, then the peer's in** (`Harness::lead_one`;
    platform/net.c's `lan_exchange`). Answering instead (read F, run the frame, send F) deadlocks two harnesses at their
    first field. A frame exchanges through its START field before it runs (its sends reach the wire at start + 1, taken
    by the next frame); a spin frame through its last update. Numbering starts at field 1, the port's first. **A harness
    leaves at its record's last field** (`end_field`): with no port to quit, two leaders exchanged empty fields forever
    and took 7 GB each -- run Rust against Rust with `crates/viewer/tools/rr.sh` (3 GB caps, no swap).
  - (lane n32) **A game info's players are DME's valid clients, not the personas** (`CZLANLobby::GetGameInfo`:
    `zNetGetValidGameClientCount`, `Receiver::valid_clients`): a joiner counts from its connect, before its persona
    object reaches the host (ctc4's 9242: 2, the personas 1). And **a port's game info carries its heap past the string
    pool's NUL**: compare lobby datagrams masked (`net::rt::Datagram::masked`, netcmp's), never by bytes -- vlan_join's
    "2 of 5 lobby datagrams equal" was 5 of 5 all along but for 9242's player count.
  - (lane n33) **Hits are the shooter's; a round goes THROUGH a SEAL** (HandleImpact's person material keeps the range):
    each part a round meets is an impact, and only HandleDamage's `m_lastprojectile` (set by a head or body location)
    and the parts with no location (`lscap`, the hands) stop a second report -- the projectile's first-hit bit is cleared
    only by func_005A5A80, not by a part with no location (rk round 1: `lscap` first, `spinehi`'s Hit with the bit set).
    **Every play source the harness waits on must stay ended once ended** (their senders are statics, never dropped:
    a second wait after the end marker hangs both sides -- rk03), **a refused play under `--vlan` must stop its frames**
    (rk01 hung an hour), and **the harness closes a number before it waits on that tick** (the sink's `now` u32::MAX):
    a frame cannot know an update numbered k is the last one otherwise (rk04 took Hit 2 a frame late, run to run).
    **No wait on the harness once the remote SEAL is gone**: no state or close comes after the one that freed it
    (rrg: the joiner hung at the host's leave, frame 3638, until rr.sh's hour).
    **rr.sh seeds each viewer from its record** (`SOCOM_SEED`, as recsuite.py): the wall clock's seed moved the shots'
    PerturbAimVector draws and the death anim's pick between runs.
  - (lane n34) **A Rust state that changes one update early takes the record's send slot**: the Sender sends on the
    record's schedule, so an extra or early own field update displaces what the record sent there (ckl1's 13080: the
    shot counter sent with the position took the reliable sequence the first Hit used; the Hit went 6 fields late). Three
    places the game's order matters: **UpdateLocalSeal runs at the `b` line, before the kit's fire** (the record's `Wf`
    is between `c` and `d`: the shots it sends are the last tick's, the shot's direction y -- `m_228` -- the next update's);
    **zNetUpdate hands DME the queued messages at the update's START**, its first receive, send, flush or field update
    (`Sender::starts_update`), not its first `field out` (13082's receive came first: the Hit waited a whole update); and
    **HitPacketHandler acts in the update before the frame's tick** -- its flinch and fall play in that tick
    (`player_hit_effects` from `lan_hits`; after the tick the joiner moved a frame late and the death anim was 141, the
    record's 142 once the mission's draws came in the game's order).
  - (lane n35) **A remote object takes only the fields its update CARRIED** (`Event::Update`'s ids: the record path's
    `record_objects`, the live path's `RemoteSink` field list): applying the whole object as field -1 re-ran UpdateHealth on
    stale bytes -- after RemoteRespawn the dead health bytes killed the remade SEAL again (rp2's host 2121). Apply them ONCE, at
    RemoteSealUpdateCallback's place (`lan_hits`, before the frame's scripts), not again in the remote's tick.
  - (lane n35) **The pause between rounds runs in the game's order**: ReplayMission's major 5 goes out with the round's
    team valves, BEFORE CMPExitState's case 5 respawns anyone (taken after, 14881 carried team 08 = 1); a respawn is
    ReCreate on the same memory (`~CZSealBody` + placement new): what the constructor never writes -- the hold words
    f60..f6c -- stays the dead body's (with 0 the player drifted 0.05 after the respawn). The game object's START bits
    (`m_net_start_flag`) are 2 until CMission::Tick's first pass, then 1. netcmp is POSITIONAL: one missing datagram
    shifts every later line -- align (difflib) before reading its counts as a regression (n35's 489/685 against n34's
    558 was one missing ack; aligned, n35 matched 649 to n34's 601).
  - (lane n36) **Online, CSealCtrl::PreTick watches the ground**: more than 0.6 s of theMission's clock without it (`now -
    m_420`) and it TeleportTo's the last ground place and ENDS the PreTick (no ThrottlesPreTick, no TickAimPitch, no weapon
    machine). The constructor never writes m_420 and a dead body takes no ground, so a respawn after a long death meets it
    exactly once (`Player::m420`; the viewer must hand `Player::clock` theMission's clock online).
  - (lane n36) **ReCreate keeps the CONTROLLER** (PostCreateSeal(seal, ctrl)): its m_wep_state timer (refreshed while an
    enemy was in sight before the death) holds the weapon up on the respawn's first machine tick, and its m_aimPitch carries
    -- but the new BODY's m_fwdlook is the constructor's level RotateHead(0) until a TickAimPitch runs (`Ctrl::head`,
    `Followed::head_pitch`: the tether reads m_fwdlook, the transitions m_aimPitch). The fresh body's target lists start
    empty (`tlist::Live::recreate`); the player's OWN death does not refuse them (only CSealCtrlAi::OnDeath clears flags).
  - (lane n36) **The respawn's AttachTo runs BEFORE ReCreate re-adds camera_effects**: Follow finds no effects node, so
    that life's camera has no sway matrix (`Play::cam_fx_lost`). With the sway, every aim point after the respawn was a
    tick off the record's.
  - (lane n36) **ThrottlesPreTick's input-off arm (SetWeaponState(2)) also runs in PostMortemPreTick**: OnMissionEnd turns
    the input off before the frame's tick, so the round end sends field 13 = 2 for a dead body too. m_netlife's
    NETLIFE_DEAD is set at the first PreTick that finds the body stateDead, NOT at the death anim's callback (72 fields
    early: its update took the record's slots). The online death drops the kit INSIDE the player's tick, before
    UpdateAimParams (`Player::kit_drop`): after the tick, the dead aim froze a tick late.
  - (lane n36) **rr.sh's HBENCH/JBENCH cap is a send-side DIVERGED of its own**: a side capped short of its record misses
    the record's next updates (ra6's host "15019: field 31/32 not made" was shot 5 past HBENCH=2200). Judge "the record
    held" with the defaults (each record's length); ckl1 with them: DIVERGED 0 both sides, netcmp 0 differ both ways.
  - (lane n37) **A LAN round's mission stream is the record's, not a fresh one**: the lobby and the load draw wall-clock
    paced (ckl1's host 17,071 draws before the mission), so the stream starts from the record's last pre-mission `[ms] Zr`
    (`padrec::pre_zr`). A DIVERGED 0 on the wrong stream is luck (n36's death anim 142). The making's sites on an MP map
    are all None: a no-AI match must be followed by the other SEAL's identical triplet. The remote SEAL's PreTick (1.0)
    runs before the scripts (3.0) and draws there. `[fe] C` lines attach at the block's I line; LAN `[rand]` lines trace
    only the brackets' draws -- count a frame's draws by its `[ms] Zc` totals (callers by `addr2line` on n13's clock7).
  - (lane n37) **Every shot is draws on the one stream, both consoles**: the fire anim on GetFirepointNode(0) -- the
    weapon's GEAR node, the point argument the firepoint's LOCAL translation (at the muzzle's world place the shell
    starts at the muzzle) --, the impacts' hit anims, the marks' RandRange (func_005ACA10's online is theNetwork's flag,
    true the whole round: sticky across the death), the tracer flyout every 4th tracer round, the shake. The death anims'
    motion.rdr `zanim_callback`s (toss_radio, seal_thud) fire through CallbackTick; a network pickup (WepPu/WepAmmoPu)
    makes a node and runs `drop_item`, whose OBJECT_MOTION needs the model's bbox. **A free walk feeds nothing**
    (MZ_FEED_ANIMS fed drop_item: its weights never drawn). **The receiving console fires the remote SEAL's shots
    itself** (CRemoteCtrl::PreTick: field 32's counter change into m_224, one FireCur a PreTick from GetFP along the
    node's forward row by the net pitch): the round lands with its marks, hit anims and tracer, the damage the
    shooter's Hit. Without it the joiner was 8 draws short from the host's first shot (1125) and DIVERGED at 13138.
  - (lane n38) **Online, OnMissionStart re-inits the HUD after LoadLensFx** (fts_mission.cpp: `theHUD->ReInit_Uninit();
    ReInit_Init()` in its network arm): CameraZoom::Reset sets the third person's lens effect and then FORGETS the activation
    (`data_00408CD0 = 0`), so the next HandleNewZoom sets it again -- `to_third_person_lens_fx` runs at frames 0 and 1. A
    lens effect set by CameraZoom::Tick runs in the NEXT walk (CCoreState::Tick: zTaskScheduler.Tick, then CameraZoom::Tick):
    the camera's handed-over zoom ticks are taken before the walk's scheduler. Search a nulled static's writers in the
    whole decomp before modelling the reader (`grep data_00408CD0`: Reset, ClearLensFx, HoldLensFx, MPExit's SetLensFxAnim).
  - (lane n39) **The round's last frame walks no script**: OnMissionComplete's `_OnMissionComplete` (inside CMission::Tick,
    ahead of the scripts) STOPS "common" and "mission" -- and ages every live particle past its life (func_00326FB0: a list
    walk over `Instance::list`'s head, 0x48848C). Between rounds OnMissionStart starts them, then CMPExitState::UnInit stops,
    RESETS and starts them again: Reset puts back the node states the sets' FIRST Start saved (`SaveNodeStates`: MP2's
    action_reset rotations, door_slab and fan1 activity -- never modelled before this lane), and the lens effect LoadLensFx
    activated is stopped with its set, so it runs a walk later. A frame with no `[fe] C` lines in a record is a real state,
    not a gap: look for what stopped the sets. And a mission frame is `[sim] F`, not `[fe] F` (the lobby's frames).
  - (lane n40) **A "stray" draw in a LAN round is some SEAL's own, by caller and by `w<id + 1>`**: name each with
    `addr2line` before modelling (the joiner's 1242 was the REMOTE's Tick_0 blink -- its eyes on only once UpdateLODFlags
    found it rendered within 8 m, by the corpse -- not the player's). **The death anim's callback runs DropItem on the parts
    BEFORE Tick_0 poses that tick** (the drop's PartInSpace reads the last tick's pose: `KitDrops` carries the parts as
    the callback found them). **Every body a round can meet takes AddDIPolys' PERSON**: the world's render trees carry no
    material (a corpse hit as metal); a dead, non-remote body hit by the remote's round still draws its death pick. And
    **ftsGetAltitudeApprox falls back to the world** (CWorld::GetAltitude) where no AI map reaches: a refusal there
    looked like an anim ending early (OBJECT_MOTION done at once), not a refusal -- check `[pw] refused` first.
  - (lane n41) **The record path is a second consumer of every network input**: a record replayed alone (`--pad-rec`
    with PADREC_REMOTE, no `--vlan`) gets only what `lanremote::record_objects` pulls from the record's `[net]` lines.
    Inputs fed only by the live harness's sinks (the game object, the Hits) were silently missing there: the client's
    aiteam_08 stayed the load's unknown (1,537 refused frame-anims on ckl1's joiner) and its player was never hit. A new
    sink in `vlan_join` needs its record-path twin, numbered the same way (an update before `[sim] F k` is frame k's).
    The host's record path cannot show this (the master receives neither): run BOTH sides' record paths, not only rr.
  - (lane n42) **A record's traced draws are a check, never a second stream**: queuing a SEAL's draws on a stream of its
    own (re-seeded to the record's state each time) keeps its picks right and silently leaves the game's ONE stream
    unmoved -- every later caller in the frame then takes the wrong draw (ctc4's joiner: firey_flames' random WAIT
    54 frames late, read as a script bug). When an effect's timing is off, recompute the frame's draws from the record's
    `[ms] Zr` state and match its `[rand]`/`[ms] Zc` callers (addr2line on n13's clock7) to see whose draw it took.
  - (lane n43) **When a held model and the viewer disagree, diff their INPUTS, not their outputs**: `lan`'s tests/seal.rs
    held the remote's body bit-exact on ctc4 while the viewer parted at 1458 -- the same `lan::seal::Remote`, so one
    per-frame dump in it, run under both, named the difference at once (the online CollidePlayers' m_distSq measured
    after PreTick's ease; the game's is the frame start's m_posW, `Body::start_pos`). A wrong input can sit unseen for
    hundreds of frames until a threshold (the wall push) turns it into a place.
  - (lane n44) **A check's queue must widen with the model**: when a lane models a new draw (n40's remote blink), the
    filter that queues the record's values for checking (`record_objects`' callers) needs that caller too -- otherwise the
    check reports the right draw as 'not in the record' and reads as a stream bug. Count the record's draws for that SEAL
    by caller (`w<id + 1>`, callers.txt) and match the model's list before chasing one.
- **The front end drawn** (`ui::draw`, `client::front`, `fe_draw`; README's row). Its traps:
  - The relocator loads at once (`sceDmaSend` on the GIF channel) and `zSysFifoSetSync(true)`
    makes each FIFO kick reach VIF1 before the next is built: program order is the GS's. A
    string calls `PreGetSprPacket` at EVERY packet that starts on a new texture (each string's
    first: `ClearSaved` after each walk empties the cache), so the font reloads per frame.
  - A font's textures are `GetTexHandle` over every loaded library: font_titlebar_01's is a ui
    library's, not the font library's (a string with no texture draws nothing, silently).
  - A texture of 512 KB or more: MakeChain's second piece sends the 16 bytes AFTER the pixels
    (`Texture::past`: the select's head, zero but `m_ver2`, word 3 = 2) -- the port's stream has it.
  - `thePipe.m_714` is `m_doUI`: in the menus RenderVisual draws translucent visuals at once (no
    alpha pass, no alpha buffer loads) -- the roller's textures stay at the world buffer's places.
  - CMenuState::Init's `GetLandmarkFarPlane` sets the camera's maxZ (the grid's diagonal, 4x the
    far plane...): with the constructor's 300 the roller's Z differed (memory still equal).
  - The roller's nodes ARE the menu's nodes in the game: the scripts' OBJECT_MOTION_FROM_TO turns
    (CQuat slerp) and positions are copied into the world's instance each frame (`sync_models`),
    and PrepModels' SetRotation takes the design's angles -- all three ROTZ's, as LoadFromRdr reads.
  - dlgMenu's VERSION text shows VERSION_STRING (main.cpp, OVL1 0x3E17E0). The port drew none
    until decomp 0dd7c36b: zui_2d.cpp restates CUIVariable as `: _zrdr` (MW's layout, the value
    first) but the host's real class puts its dynamic UIVarMixin first, the value 8 bytes in --
    every zui_2d.cpp read of a variable (UpdateUIVar's Format, CPlainBmp's IsString, list boxes)
    read the mixin's table pointer as the type. Settled with port ops 30/31 (the port's own front
    end run to the main menu, the TEXT's string read). Recordings made before the fix (rec3, rec5)
    lack the text: `FE_UIVARS=0` refuses it (`Front::draw_uivars`).
  - The pop-up is deleted at every menu Clear (`CleanPopup`) and made fresh by GetPopUp: its text
    starts white again and its buttons unshown, per menu, not per run. Its text's lines take the
    text's colour from BEFORE the command's SetColor (SetString runs first) -- the first pop-up of a
    menu is white, the next in the previous command's colour. Its buttons' captions pulse (YES, the
    focus look `m_pressed`, 0.5..1 over 0.5 s) with the dialog's Tick, every frame.
  - A teletype draws at depth 0 and its cursor after the string's packet: the cursor's x is the
    pen's last place MakePacket leaves (`m_shortLength`), so it cannot be built before the string.
    Its alpha is the Tick's (128 while typing, 96 + 32 sin(cc) when done, or the fade). Both the
    teletype and the pop-up end with `zVid_Scissor(0, 0, 640, 448)`: a SCISSOR_1 kick of its own.
  - A design background is added only when PrepTexture finds it (`ui::fe` builds the menu without
    the test): dlgIntroScreen's " " drew the last TEX0 (the font page) full screen until the draw
    tested it.
  - The 2D packets' first corner Z (and other unwritten scratchpad words) differ from the port's
    (its scratchpad history is RenderWorld's too); the GS reads the sprite's second Z: harmless.
  - The double buffer's parity from boot: the run's first frame is CMenuState::Init's (CGame::Tick
    runs the queued switch's Init and not the state's Tick: its scripts tick, nothing is drawn, no
    swap); every later menu frame flips (TickMPEG's and playPss's films write DISPFB themselves, not
    zVid's buffers). Drawing that first frame put this side one flip off for the whole run. Not
    reached by the records: OnPop's `m_skip_swap = 2` (a state popped back to the menu). fe_draw
    checks the model against each field's restore (`FE_PARITY=record` takes it from there). A
    fresh `Gs` per field: the last field's caches made fields after the first differ.
- `chars` / `motion` (ops 25, 26: characters). Their traps:
  - **Op 14 does not unload a world op 25 made a SEAL in** (refused: status 0): one oracle per map.
    CMission::Close's character teardown then UnloadTheWorld faulted in ~CModel (a model's instance
    list holding a freed node); the rest of Close is not run and which part matters is not known.
  - Body-part ids are handed out in the game's order for the whole run (`BodyIds`: skel_root 0,
    rifle/pistol/grenade/weapon the top four of 32 slots, rifle_out 32; `func_0058CB30` below 28,
    then -1, which ends BodySetup's branch; `func_0058CA60` unbounded): character.rdr's body items,
    gear nodes and gears, then each SEAL's BodySetup, its scripts' extra objects (BodyAddAnim), its
    gear and eyes. A test must make the SEALs in the oracle's order.
  - `Acquire` sets mode 2 (bits 16-17 of word 0x58) on the type's and each gear's LIBRARY model:
    InitNodeParams copies those bits into every later instance.
  - A cloned mesh's levels carry host pointers (SetMeshBuffer: the buffer, each palette matrix,
    each data select's address): op 25 sends them made symbolic again, which is exactly the source
    model's head as hookupMesh left it; a resolved texture select (5) is compared by kind.
  - RenderMesh and BuildMatrixPalette write the palette through the uncached mirror (`| 0x20000000`):
    the port's heap has none (decomp `Z_UNCACHED`). The palette is `sceVu0MulMatrix(top, parent,
    child)` down from the mesh's node, the unit matrix pushed there.
  - The pose reads the RAW tracks (CEntity's constructor sets `m_interpolate_animations`): lerped
    8.8 positions, slerped 1.15 quaternions (`CQuat::Slerp`: acosf/sinf, the host's libm, agreed),
    the nearer frame within 0.01 of either. AnimPush takes a position from the script only for the
    "kept" slots -- skel_root, hips, both biceps, both shoulder weights -- and those past the
    script's `m_nBodyObjects`; every other part keeps its node's translation.
  - **A script's root travels**: func_00577DF0 leaves skel_root at the script's position, x and z
    included (the run's root ~21 units along its path: the first run picture drew the SEAL out of
    place, looking raised). `CZSealBody::Tick_0` zeroes the root's x and z after posing (the travel
    is the movement's) and keeps its height: op 26's flag 4, `Seal::pose(.., root_xz)`; draw with it.
  - A made SEAL's parts hold the anim set's bind pose (`func_0058C600`: BindAnimSet(type's first set,
    Stand, standing), the top blend's first anim as ACTIVE_ANIM::Clear left it -- frame 0, no
    fraction -- posing the PARTS only; the nodes keep the model's matrices until a tick's
    OrientParts): `gamez::animset`, `Cast::animsets`, `Seal::bind` / `orient_bind`. The anim type
    names are the engine's table (`data_00661060`, OVL2: 137 pointers) read out of the decrypted
    image, the sets' own types numbered after; `include`s are inherited AFTER every set is read and
    OVERRIDE a set's own records; a script's archive is whichever `Register` (common 1, then the
    map's 2) last marked its motion.rdr index. Still not known: the item slots with no node.
  - **The SEALs' `clib` is CHARSETCUSTOM (16)**: AddTextureAssetCharacter's FindMeshTextures takes
    the FIND arm -- the clone's own `m_dynTexList` (the source's and each LOD's) -- not the tree's
    walk; the set gets a buffer of its own named after the node, appended to the manager's buffers
    (`TexCmd::LoadSet`: `Setup` at TexBufParams then Load). The common set (CHARSETCOMMON's library,
    no node, no buffer) is made first and is empty, so RemoveEmptyTextureAssetCharacters drops it at
    the next RenderWorld.
  - **A player's SEAL casts a shadow** (PostCreateSeal: `AddShadow`, a render map and a light map in
    the world's list): op 17's lists go [1, 0, 1] and RenderWorld runs the shadow pass first
    (`pkt::frame::shadow`: CRenderMap::Update, RenderMeshShadow/RenderNodeShadow under 0x4B4A60,
    zVid_FrameRestore, the camera block again; BuildLightMapList's shadow for the three nearest rings,
    VuShadowMap). Its traps: the constructor's `up` leaves two lanes to the stack (decomp a151ec83
    zeroes them under Z_PORT, as func_00307700's); `1UL << 32` is 32-bit on the host (abi.h widens
    `long`, not the suffix: the port's SCISSOR word was all ones until the same commit);
    `RenderMeshShadow` forces `SetLOD(0u, 1u)` -- the unsigned overload, LEVEL 1 clamped, not a range;
    AlphaEnable(true) stays on after the pass (no z-write kick before the walk); the shadow pass's
    VuObjectSetup reads the clip word (`data_004B4E58`) before any FOV test -- the LAST frame's, so
    a frame hands it on (`WorldFrame::clip_word`); zVid_FrameRestore refs `framecode` as zVid has
    patched it (FBP = renderBuf), not the image's. Op 50 reports the maps; the tests make the first
    SEAL the player (`CHARS_AI=1` the old all-AI run).
  - The walk with `m_drawCharacters` off still calls RenderMesh for a SEAL: it tests the FOV (the
    clip register takes it), marks the in-view bit and returns; the sets' TestFOV then rewrites the
    bits, and the far rings' walk may again. The character pass draws a set's nodes by that bit.
  - RenderDelayedNodes switches the camera's altitude fog per node by the SEAL's first visual's bit
    19 (most MP maps have it on); RenderMesh's own RenderVisual must see the mesh node's box as the
    node box (a stale one picked other maps' local lights).
- **Speed** (the viewer's frame; README's table). Its traps:
  - `perf` is not allowed here (perf_event_paranoid 3) and the box is shared: wall-clock numbers
    swing 2x with the other lanes' load. Compare builds interleaved (`crates/viewer/tools/
    identity.sh bench`), and count instructions with valgrind's callgrind, which is deterministic
    (`vu --example bench` with `--toggle-collect='*Vu1*run_as*'`; client's `frame` example with
    `WORLD=1` for the whole pipeline without a GPU); a sampling profile is gdb attached in a loop.
  - Every speed-up is held byte for byte: `identity.sh check` against master's build (references
    in `~/.cache/socom-view/perf-ref/`, never in the repository) and `client/tests/threaded.rs`.
  - The GS thread (`Pipeline::set_threaded`): `Gs` moves there and back, `self.gs` is a stand-in
    while it runs -- `settle()` before touching `gs` (or what the kick hook shares) outside
    `after_gs`. The kick hook runs on that thread: the viewer's GpuGs is `Arc<Mutex>`, not
    `Rc<RefCell>`. One frame in flight at most.
  - (lane vujit2) In a threaded pipeline the mission's calls queue too: `render_world`, `fifo_phase`,
    `fifo_load_phase0`, `ztest_on_write`, `feed_vif`, `feed_path3` and `swap` start the GS thread instead of
    settling, a frame ends at `swap`'s flip and RenderWorld waits for all but the last frame sent. Anything that
    reads GS memory (a read-back, `gs.mem`, the GpuGs) settles first; the stand-in GS answers only `rasterize`. Do
    not add a `settle()` to `--play`'s per-frame path: it serialises the simulation with the GS again.
  - `Pipeline::set_vu_threaded` (on for `--play`, `VIEW_VU_THREAD=1` for the map viewer): VIF1/VU1 on a third
    thread between the packets and the GS. Everything for the GS then goes through that thread (`to_gs`), in
    order; `FrameStats`' VIF/VU counts and times are not counted while it runs; `keep_kicks`/`kick_probe` keep
    VIF1/VU1 on the caller's thread. `tests/threaded.rs` holds both stages (`THREAD_MAPS=all`).
  - The GPU back end's write-backs and merges read back only the rows they use; a write-back is not a choice
    (the float colour on the GPU is not memory's: skipping one changes later blends).
  - (lane vujit3) **What the write-back fed can be fed on the GPU instead** -- skipping a write-back is wrong, but
    giving its reader the same values without memory is not. M51's per-frame pair: the 256x256 pass (FBW 4) tests
    the scene's Z16S depth through a bw-4 view of the same memory (ZTST GEQUAL, ZMSK: the ZBUF takes FRAME's FBW,
    so a buffer of another width over the same blocks), and seven PSMT8 textures (CLUT) read the 256x256 CT16
    target. `alias_copy` (a depth buffer only tested takes another depth buffer's blocks of its format: the stored
    Z is the drawn value, so the copy is exact) and `gpu_texture` (alias.wgsl's texdec: each texel's bits out of
    the pixel's value as `value_of` stores it, then gs::tex::texel's CLUT/TEXA). The source buffer stays unwritten
    until something on the CPU reads it. Invariants: two buffers over one memory are never both unwritten (the
    alias only when the kick does not write Z, its target not dirty); the copy/decode is redone when the source's
    `draws` count moves. Held: `SOCOM_GPU_VERIFY=1` checks every copy and decode against the write-back's result
    (panics on a difference); `SOCOM_GPU_WRITEBACK=1` is the old path.
  - (lane vujit3, fixed by vujit4) **`sync()` marks only the buffers it wrote back as current** (`writeback`
    records its own buffer's blocks): it once marked every buffer, so a buffer over another's memory (M51's bw-4
    depth view) kept its old contents over what the sync stored. Now the view merges its 512 blocks after each
    sync (`GS_DEBUG=1`). It changed no output anywhere measured -- the mid-frame alias copy overwrites the view
    before the pass reads it -- so `identity.sh` (which runs no mission) kept its references and `--sync-all`
    still does not exercise that copy: hold GPU-side changes with `SOCOM_GPU_VERIFY=1` on a lazy run.
  - A merge over a dirty buffer replaces its draws with memory's (M51's 256x256 target sits under the texture
    loads: 512 blocks a frame). Memory's bytes being the same is no reason to skip it.
  - The transfer skip (`Gs::image`): a whole transfer is skipped only when every block it last
    wrote still has the generation it left and none is held by a GPU buffer (`watch_fb`: a write
    there makes `render` re-read memory over its draws). Whole loads never repeat (the buffers
    overlap: the common buffer overwrites part of the world's every frame), single transfers do.
  - `float::hw`: the arithmetic in inline assembly, not intrinsics -- LLVM assumes the default
    MXCSR and may move an intrinsic's add across the `ldmxcsr`; non-`pure` asm stays between the
    guard's load and restore. Everything a run computes in floats must be the hardware's then (the
    software `div`/`sqrt`/`rtz` assume round-to-nearest f64): the round-to-nearest control keeps the
    software forms and the host's MXCSR.
  - Mops: `lo()` fills `e` with the lower op's dest bits; a Mop kind that reads `e` for something
    else must clear it (M_IB read random dests as "use the slots" until the fuzz caught it). The
    fuzz (`VU_FUZZ_N`) catches what the replay's 3 programs never reach: run it after any Mop change.
  - Mops run compiled (`core/tc.rs`: a handler per Mop, chosen when the plan is made). A new Mop
    kind or field needs its handler and its `handler()` pick; the replay's `coverage` runs take
    `run_block`, not tc -- tc is held by the fuzz and by `vu --example bench` (every recorded
    launch checked). Blocks chain inside tc only through a plan already checked in this run.
  - (lane vujit4) **`Vu1::set_micro_trusted(true)`** (the VU1 thread, `sim::body::Vu0`, vu's bench): the caller
    writes micro memory only by `load_micro` / `code_changed`, so a plan checked once stays checked until the
    plans are cleared. Never set it on a `Vu1` whose `micro` is written directly (tests, the replay, op 19's
    oracle copies): it would run stale plans. `load_micro` of the word already there drops nothing.
  - (lane vujit4) **The sim's collision is VU0 launches of a few pairs** (`sim::collide` di_hit / load_plane,
    ~70% of `--play`'s simulation in gdb samples): per-launch costs (the Timing reset, the plan lookup) matter
    there as much as pairs. OPMULA/OPMSUB (`M_UOUTER`) and WAITQ/WAITP are compiled now; anything still left
    to the whole-pair fallback (`tc::pair`) shows up as `pair` in a profile.
  - (lane vujit4) `VU1_REPORT=N` (the VU1 thread) prints per program the launches, pairs, packets and ms every N
    frames; `VU1_DUMP=path` adds micro memory and per-pair counts (a coverage run: not compiled, slower);
    `VU1_SPEC=1` runs each launch a launch early and compares (the question a second VU1 worker turns on).
    Programs are keyed by the start pair (an MSCNT continuation by the pair it resumes at: M51's pair 873).
  - (lane vujit5) **VU1's launches are not independent: a second worker running them ahead does not pay.**
    `Vu1::run_tracked` + `Track` (core/track.rs) give a launch's exact read-before-write set (memory by the word in
    the compiled handlers, registers by each plan's static summary, the flags and CLIP's shift by what the run
    read) and `valid`/`commit` lay a run made on a guessed start over the truth; the fuzz
    (`tracked_runs_commit_only_what_they_read`, with planted controls) and `VU_BENCH_TRACKED=1` (every recorded
    launch from its exact start: 131,275 committed and equal) hold them. Measured on M51 `--play`
    (`VU1_SPEC=1|frame`): from the launch before's start 0 of ~2,500 launches a frame commit (the pc-0 dispatches
    set VIs the pair-873 renderer reads); from the chain before's (a chain: the pc-0/1656 launches and the 873 one
    after) 0 of ~330 (vi9, vi11, vf1-4, and quadwords 40-130 / 424 / 720 the chain before left); from the frame
    before's start, ~1% of a frame's pairs run before the first refusal (quadwords 240-279, read early in every
    frame, written by the frame before). Value-predicting those is the only way on; don't build the pool first.
    A guessed start's run must have `step_limit` set (one went 2 M pairs) -- and a real 873 launch can exceed 30 k.
  - (lane vujit5) The per-launch cost: `Plans::entry` keeps each launch start pc's plan for the empty Sig (no
    `get` or Sig compare), `Sig`'s eq is by hand (the slice compare was a memcmp call), and the 1 KB `ready`
    array is zeroed only after a run stepped pairs (`ready_dirty`: the compiled blocks never write it; the flag
    instances and the VI history are read only below their counts). `vu --example tiny`: 686 -> 434
    instructions a 4-pair launch (callgrind). valgrind ignores the MXCSR: under callgrind the bench's "wrong"
    counts are valgrind's rounding, not the interpreter's -- count instructions there, check results natively.
  - (lane vu1native) **The microprograms become native Rust** (`vu::native`; the plan and its order:
    `docs/vu1-native-plan.md`). `Vu1::set_native(true)` (`sim::body::Vu0`, `client::vu0fog`) runs a launch as
    hand-written Rust when micro memory hashes to an image it was written for (`native::image`: r0001's VU1 and
    VU0 images; anything else `Refusal::Image`) and every routine the launch needs is native (VU1: every command
    handler the list at qw 340 names, `vu1::covers`); otherwise the interpreter (`Vu1::run_interp`, the oracle).
    **A difference against the interpreter is a bug in the native code until proven otherwise**: hold every
    change with `tests/native_fuzz.rs` (the game's own images, random inputs; `VU_NATIVE_FUZZ_N`),
    `tests/native_plant.rs` (planted faults the fuzz must catch), `tests/native_replay.rs` (every recorded
    launch the gate takes) and `VU_NATIVE_CHECK=1` on a live run (both engines, a panic with both states at the
    first difference). `VU_NATIVE=0` is the control (with the `oracle` feature only: lane vu1final). Write each routine from `vu --example plan_dump` (each
    pair's stall, the FMAC a FMAND sees, a branch's OLD VI reads, Q/P pending -- the interpreter's own timing
    facts) and cite the pairs; compute everything (`vf00 + x` is not `x` under DAZ) and write every register
    the pairs write. Native `RunResult`s carry no clocks (`cycle`, `t`, `steps` 0).
  - (lane vu1clip) **The VU1 clip path is native** (`native/vu1/clip.rs`: tags 2/76, 4/78). Until a whole list is
    native, hold a VU1 handler PER INVOCATION: `native::check_handlers` (the interpreter stepped with `Vu1::snaps`, each
    native handler run from its jump-table entry's machine, compared at its exit, pairs included) --
    `tests/native_handlers.rs` on the recordings, `VU_NATIVE_HANDLERS=1` live. Every handler counts its pairs exactly
    (`Cx::steps`: the gate's runaway refusal and the comparison need it). Traps: a branch reading vi08 two writes back
    (`analyzeBranchVI`) reads a value from BEFORE both, and a stall on the pair between (1686 on an ILW) changes which;
    a delay slot restarts the history; a branch can sit in a `bal`'s delay slot (1767). The gate's list walk is a
    conservative filter (handlers move the cursor: 1053/1096); the fuzz holds a native run the gate refused to the
    interpreter. A recording's FIRST snapshot can precede the micro load (a-frontend): take the image by its hash.
  - (lane vu1rest) **The rest of VU1's table is native** (`native/vu1/{maps,skin,rest}.rs`; `rest.rs`'s doc
    accounts for all 61 jump-table entries by lane). The map passes end in `jr vi06` INTO tags 40's/42's bodies (752,
    847) and tag 0 in `b 0` (the header): a pass runs its tail through that tag's own handler (its `b`/NOP table pair
    uncounted), so it is native whole only once those are; until then it refuses at the tail (`Refusal::Jump`) and
    `check_handlers` holds its body to the interpreter's machine AT the tail pc (`to_tail` counts). The skinned mesh's
    continuation is `handler(SKIN)` (1656: an MSCNT, or a dispatch that jumps there) and `launch` takes pc 1656; its
    list goes on from the cursor the launch before left. Traps: 1260 writes vf27.w from both halves (the upper lands
    last); 1291's FMAND reads 1287's MAC; tag 52's second loop pass kicks qw 32 (1289 clobbers vi05). Light, shadow
    and projected maps, tints, decals (70), 80, 90, 98, 0, 68, 74 never ran in a sample: `tests/native_rest.rs` (shaped
    from vis_vu.cpp's builders) is their only hold. A random command list over random memory runs these handlers
    away (counts of 65,535): the random-list fuzz maps them to 66.
  - (lane vu1pipe) **VU1 runs native in the product** (`client::Pipeline::new`: `set_native(true)`; `VU_NATIVE=0` the
    control): the header at pc 0 (`native/vu1/head.rs`) and the common pipeline (`native/vu1/pipe.rs`: tags 6-46, 64,
    84-88, 100, 104-112), with the clip path and N4's rest the whole table (140,000 of 140,000 recorded launches).
    The gate's list walk stops at tag 82 and at the cursor-stepping commands (`vu1::moves_cursor`: the passes, 68);
    past them a command not native refuses mid-launch and the interpreter reruns the launch (the oracle build; since lane vu1final the product has no gate 2 and panics on any refusal). Traps: within a pair the upper's operands are
    read before the lower writes (`itof15.w vf21, vf20 | lq vf20`) and its result lands after the lower's store
    (`itof4 vf21 | sq vf21`: the OLD vf21 stored); the I bit's LOI is set before its own pair's upper; MAC is folded
    from the newest FMAC once per handler (`Cx::fm`/`fa`, `Cx::flush`: MAX/MINI/ITOF/FTOI write none). A fuzz that
    runs the interpreter after a native mid-launch refusal on a list the run overwrote (a count with bit 15 set sweeps
    memory) kicks gigabytes: `native_common::both` compares only whole native runs and runaways, and
    `check_handlers` (a snapshot per command) only launches that ran whole native.
  - (lane vu1final) **The interpreter is the oracle, not the product** (`vu`'s `oracle` feature; `client`'s and
    `viewer`'s `oracle` features pass it on). `cargo build --release` links no interpreter (`core/interp.rs` with
    `interp/{tc,track}.rs`, the planner, `tables`; `nm -C target/release/viewer | grep -c 'vu::core::interp\|run_interp'`
    is 0): `Vu1::run` is `native::run_native` -- the image cached by `micro_gen` (the product writes micro memory
    only by `load_micro`; a direct write needs `code_changed`), no list pre-scan, no start copy. **A launch the
    native code refuses PANICS in the product** (the refusal, pc, micro hash, start registers; memory is as the
    native code left it): there is nothing to rerun it on, and `after_launch` would only have counted an `Err`
    (`vu_errors`) -- a silent wrong frame. `set_native(false)`, `VU_NATIVE=0`, `VU_NATIVE_CHECK=1`,
    `VU_NATIVE_HANDLERS=1` panic there too ("build with the oracle feature"); `VU1_SPEC` and `VU1_DUMP`'s
    coverage exist only in the oracle build. Every test enables the feature through a dev-dependency (`vu` by a
    self dev-dependency), so `cargo test` is unchanged. The holds and how to run them:
    `cargo test --release -p vu` (native_replay: every recorded launch through `native::launch`, plus the product
    path's refusal; native_fuzz with N3's 100,000-pair limit; native_plant; native_rest; native_handlers; the
    interpreter's own replay/fuzz); live, `cargo build --release -p viewer --features oracle` then
    `VU_NATIVE_CHECK=1` / `VU_NATIVE_HANDLERS=1` (the oracle gate: pre-scan, 16 KB start copy, interpreter
    fallback); `identity.sh check` against frames rendered by the build before the change (the shared Nov-15
    references are stale: render a ref set with the old binary into a lane directory); `THREAD_MAPS=all cargo
    test --release -p client --test threaded`; `recsuite.py --bin` the product viewer. Cost:
    `vu --example frame_bench native|product|none` (`product` is the product's path, measurable from the oracle
    build).
- `pkt` (op 17, `Frame::render_world`) -- RenderWorld whole. Its traps:
  - **Op 15's walk is not the decomp's in two places**: RenderVisual's `opacity` is ONE variable
    across a node's visuals (DrawLOD's fade carries to the next visual; op 15's oracle walk copies
    it per visual -- world mode follows the decomp: MP9 and M82 differed), and RenderNode's facade
    passes `(CMatrix *)m_camera`, the vtable pointer on the host (decomp `world` 4470cfd7 fixed it
    under Z_PORT; op 15 had passed `&cam->m_matrix` itself). M51's clutter grass differed until then.
  - The grid's ordered walk reads the entry PAST its count when a ring adds none
    (`buildOrderedCellAtomList`: `a->ring == ring` on the last frame's stale entry): op 17 makes every
    entry's ring -1 first; `Frame` starts from the same. A cell's atom list is the newest first, and a
    bump-mapped landmark that stays a world child was MOVED to the front of its cells by
    LandmarkList_Search's SetMatrix (UpdateGrid) -- M53's sky.
  - A clutter list's `m_ContainsRepelClutter` / `m_max_farFadeSq` are the heap's until the first Add
    (empty lists: not compared). A prop is drawn once a frame (`m_bits18`, the frame stamp); its list's
    alternation (0x18) draws the front (non-reflective) part in the first cell pass and the rest in
    the second. Op 17 counts list ENTRIES whose prop was stamped, not props.
  - The alpha buffer's frame list (`SetDynTexList(&m_alpha.m_dyntexlist)`) holds each translucent
    visual's `m_dynTexList` -- its views' textures, the detail layers', and for a transparent visual of
    the world's tree the mip levels `GenerateLightList`'s `AddMipLevels(.., 19)` appended at load
    (`FindMipLevel`: the first texture whose mip parents list it) -- its material's texture, then the
    light map, the overlay (CCoreState::Init's noise; none on the oracle), the world's decal textures
    and the particles' list. The last two are runtime state (weapons, particle sources): op 17 sends
    them; the viewer has neither. The particles' list RenderWorld reads is `func_00324A60`'s, a draft
    returning the IMAGE's 0x45C460 -- not zparticle.cpp's host object.
  - `CVisual::Init` sizes the light lists with null entries (`func_0028B0E0` is a resize); the game's
    earlier frames empty them. A fresh oracle's first RenderWorld read the projected list's null
    entry (VuProjectedMap) until op 17 cleared them.
  - Op 17 flag 4: the stream's FIFO markers interrupt (the port's VIF runs InterruptFromVIF1 at once);
    op 17 empties the queued commands first so a request leaves the texture manager as it found it.
  - **MP1 is dark by its data**: fog colour (0.125, 0.137, 0.157) as FOGCOL ~0x20/0x23/0x28, fog A/B
    255.36/-0.365 (fully fogged ~700 units out), the altitude fog on (bottom 10, top 50). The default
    camera (the atoms' centre) sits by a hillside 440 units from anything lit; from inside the map
    (`--shot` at eye (1880, 110, 1130)) the snow, trees and a lit outhouse show.
- `overlay` runs the disc's own boot to decrypt the engine (never a decryptor of our own, never
  socom-unzipped's code: it is GPL-3.0, this repository MIT -- read it, write from the MIPS). Its
  traps:
  - Run the loader, not its four DNAS calls: `0x1C59C0` does the file reads, DNAS.BIN's init,
    the calls and the inflate, and gets the arguments right by construction. DNAS.BIN's 131
    self-encrypting blocks need no static pass here: each decrypts itself on entry and
    re-encrypts on exit, and `Mem` decodes a rewritten word again (the Python harness decrypts
    them ahead and disables the decryptors; that is its choice, not the disc's need).
  - Take each image at `0x181D80(image, len)`, the step after the inflate, and do NOT run it:
    it zeroes the `.bss` and calls each pointer in the header's `[+0x18, +0x1C)` (`0x182840`: the
    overlay's static constructors, engine code that changes the image's data). The reference images are the inflate's output exactly.
  - Stub only `_InitSys`'s kernel patch search (`0x1AC9D8`), not `_InitSys`: it also creates
    the libc lock semaphores (`0x1AC8C0`), without which `malloc` waits on semaphore 0 forever.
  - The console identity S-commands (0x22/0x24/0x26) and the clock (0x01) are made up: the
    disc's package is not personalized, and the digests prove the output does not depend on
    them. A memory card's package would be (it was encrypted for the console that saved it).
  - An unknown syscall or RPC is an error naming itself, never a silent 0: that is how each
    stand-in was found, one at a time.

- **The native renderer** (`client::native`, lane r1; README's row). Its traps:
  - **The command list carries data**: a detail pass's 8 quadwords a layer (`.z` layers), a specular map's 11 a
    pass, a shadow map's 14 sit inline after the command (VU1's cursor vi14 steps past them). Walk it
    (`vertex::read_list`/`commands`), never `take_while(!= 66)`: the data's low halves read as tags.
  - **`vf00` is (0, 0, 0, 1)**: `addx.w vfR, vf00, ..` adds 1.0, not 0 (the specular map's alpha was off by one;
    the projection's F is 1 + 254 = 255). Compute every `vf00 + x` with `hw` (DAZ and -0 change bits).
  - **Tag 114 clears 39.w before a map pass, 116 sets it after**: a pass redraws only bit-1 records, and VU1 memory
    keeps 39.w for later launches (the native launch writes it back). On the clip path it changes per polygon.
  - **Tag 64 skips tag 40's `lq vf20, 38`**: its colour scale and ACC are vf20 as tag 8's software pipeline left it
    -- the position quadword loaded past the last vertex (n + 2), or a record whose flags tag 6 rewrote.
  - **A skinned mesh is one launch a bone** (82 ends at the E bit; MSCNT resumes at 1656 with the LAST bone's flags
    in vi05): only the launch after bit 2 is native; vi09 (the first bone's count) is its vertex count.
  - **The GPU's f32 is not exact enough where later draws compare**: the projected XYZ (depth tests: grass rooted in
    terrain speckled), large ST over repeating textures (the specular and shadow maps): those come from the CPU in
    VU1's arithmetic. Lighting/fog/colour on the GPU land within a unit.
  - **VU1 draws the clip path per polygon** (its strip, then each pass's): all strips then all passes differs where
    polygons overlap (M51's rock); group by an exact interior-overlap test.
  - **Never grow a whole-buffer per-draw cost**: the main colour buffer is a texture source too (the post effect),
    so per-draw block marking went 3 -> 12 ms; `render::Track` logs rectangles and answers per block lazily.
  - **A skipped launch leaves VU1's registers as they were**: what later launches read must be written back by hand
    -- qw 39.w (114/116) and vi08 (the line clipper's first plane test reads the launch's ENTRY vi08: tag 6 leaves
    1, the triangle clipper 76/40 by where the last polygon emptied). A new handler on the native path: list what
    it leaves that a later launch reads.
  - **The VU1-held checks need VU1 to run**: the viewer keeps the native renderer off under NATIVE_VERTEX_CHECK /
    NATIVE_STATE_CHECK (with it on they silently compared against no kicks).

## The GS (`crates/gs`, `crates/render`)

Held to socom2-native-port's gs.c on fields recorded from the port (its gs-record branch:
`PLAT_GS_RECORD`, format in `platform/gsrec.h`; `test/gsreplay.c` replays a field through gs.c alone,
deterministically). **Recordings are game-derived: `~/.cache/socom-gs/`, never in a repository.**
The traps met so far:

- **gs.c's texture cache saw transfers, not drawing** (fixed in the port 2026-11-15: `wr()` bumps a
  block's generation when it draws into one a cached texture was read from). A texture the game
  draws into (M51's post effect samples the frame buffer and the Z buffer as CT32) was sampled stale
  in recordings made before the fix; the model decodes from memory as it stands, the GS's answer.
  `tests/recorded.rs` replays twice -- its own decode and gs.c's decodes (`SamplerScript`, the
  recording's TEXUSE) -- and on a recording made after the fix both agree exactly, stale 0 (M51
  4300-4307: 91,227 textures, 4 MiB and the frame equal); older recordings still show their
  drawn-into textures as "stale in gs.c".
- **The port's gs.c ran PATH1 under VU1's MXCSR** (round toward zero, denormals flushed: an XGKICK
  comes mid-run). A live field and gsreplay of it then differed by a few hundred bytes. Fixed in the
  port (vu1.c); a recording made before the fix will not replay exactly.
- **Frame F shows field F-1's drawing** (double buffering): the image test compares the buffer field
  F drew with gs.c's memory after F and with the port's frame F+1, not frame F.
- **A frame buffer's GPU texture is taller than its memory**: FBP 4480's lines past 448 are the Z
  buffer at 8960. A buffer's area (what it aliases, what it watches) is the lines its draws' scissor
  reaches, not the texture's.
- gif.c's fast paths read PACKED quadwords in place: a path's held words past `nq` are stale in gs.c
  and not compared.
- `soft` is gs.c's arithmetic operation for operation (double planes, float steps, the casts): reorder
  an expression and pixels move by one.
- The GPU blend is exact up to the GS's truncation; Cd is the buffer's float, COLCLAMP and a 16-bit
  buffer's 5 bits are applied at write-back, DATE and C = Ad outside DstAlpha forms are not modelled
  (`Stats::approximated` counts them; none in the recordings so far).
  - `pkt` (op 15): **a packet sends quadwords it never writes** -- `VuCommand` leaves word 3,
    `0x3B6870` the tint quadword with the tint switch down, a fog-less `VuObjectSetup` its fog pair
    and the header's word 3 -- so the scratchpad is modelled as memory (`spr.rs`, both buffers, the
    ring's alternation, `zSysFifoKick`'s pad, `zVid_ZTestOnWriteSet`'s one-quadword packets that move
    the ring); op 15 zeroes the buffers first. The negative control that forgets the history fails.
  - The clip word VuObjectSetup sends (`data_004B4E58 >> 8`) holds the VU0 clip register's HISTORY:
    the port's `sceVu0ClipBBox` ORs the register's whole 24 bits, the last call's corners in it. Model
    the register across TestFOV calls ([`pkt::vu0::Clip`]); op 15 clears it first.
  - vis_vu.cpp reads the camera by MW's raw offsets (+0x400 the clip set, +0x4E0/+0x500 the fogs,
    +0x130/+0x134 fog A/B, byte 335 the altitude switch): the host's CNode is 0xD0 long (its matrix
    at 0x10, after the vtable pointer), every CCamera member 0x10 later. The port sent the matrix
    set's VU pointer as a clip point until socom-port's decomp-patches 0028 (Z_OFS). RenderNode's
    `(CMatrix *)m_camera` for a facade reads the vtable pointer on the host: op 15 passes
    `&cam->m_matrix`, the PS2's meaning.
  - `func_00307700` (VuSpecularSetup's frame) crosses the band's direction with an `up` two of
    whose lanes are the stack's leftovers in the original; the port zeroes them under Z_PORT (decomp
    e0e9b4c7), so the frame is computed (`specular_frame`) and compared: no word is unknown now.
  - `CCamera::m_do_region_test` is on in the image and `m_SeeRegions` the constructor's 1: an
    `m_apply_clip` node in any region but the outdoors is not drawn until the camera's regions are
    set (op 15's request carries them).
  - Statics a request inherits from the last: `m_applyDetailTexture`, `m_rangeSqdToCamera` (set by
    RenderVisual only for a visual with detail layers), `m_local_light_cnt`, the camera's regions --
    op 15 resets each; a static read without being written is a cross-request difference.
  - `CLight::_Copy` copies the ranges and the colour: an instance's lights are lights (the world's
    list missed MP1's alarm horn and shack lights until the copy kept them).
  - Host pointers in packets (DMA tag addresses, a texture's `this` in its select, a blend list's
    copy) are carried as `spr::Ptr` and compared by relocation: one base per archive and per
    texture block, one value per texture and per copy, learned at first sight.
  - `sinf`/`cosf` are the host's libm (`f32::sin`), as the port's are its i386 glibc's: the
    camera's trigonometry is compared first on every frame and has always agreed.
