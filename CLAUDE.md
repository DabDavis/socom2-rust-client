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

## The GS (`crates/gs`, `crates/render`)

Held to socom2-native-port's gs.c on fields recorded from the port (its gs-record branch:
`PLAT_GS_RECORD`, format in `platform/gsrec.h`; `test/gsreplay.c` replays a field through gs.c alone,
deterministically). **Recordings are game-derived: `~/.cache/socom-gs/`, never in a repository.**
The traps met so far:

- **gs.c's texture cache sees transfers, not drawing.** A texture the game draws into (M51's post
  effect samples the frame buffer and the Z buffer as CT32) is sampled stale there. The model decodes
  from memory as it stands, which is the GS's answer; `tests/recorded.rs` therefore replays twice --
  its own decode (differences must be drawn-into textures) and gs.c's decodes (`SamplerScript`, the
  recording's TEXUSE), where everything must agree exactly.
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
