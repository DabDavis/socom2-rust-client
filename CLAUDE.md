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
    whose lanes are the stack's leftovers: those 16 words are `Word::Unknown`, not compared, and VU1
    is followed only to the first of them.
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
