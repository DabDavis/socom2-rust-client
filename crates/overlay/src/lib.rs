//! The engine's two overlays -- OVL1 `ftscore` (0x1E7000) and OVL2 `zsealetc` (0x4C5380), the
//! MWo3 images that hold all of the engine's code, its VU1 microcode among it -- decrypted off the
//! player's own disc by the disc's own code.
//!
//! `SCUS_972.75` carries none of the engine (its overlay segments are `FileSiz 0`); it ships in
//! `RUN/RAW/APACHE00.ZDB` under DNAS and zlib, and `OVERLAY/REL/DNAS.BIN` -- itself an MWo3
//! overlay, loaded into the OVL2 slot first -- is the decoder (`../docs/storage.md`). Here the
//! boot is run as the console runs it: MAIN loaded from the ELF and its crt0 run to `main`,
//! `sceSifInitRpc` and `sceCdInit` as `main` calls them, then the loader's disc path (`0x1C59C0`):
//! DNAS.BIN read into the OVL2 slot, its init, and for each of the two packages the four DNAS
//! calls, then MAIN's own inflate into the slot. DNAS.BIN's 131 self-encrypting code blocks
//! decrypt themselves on entry and re-encrypt on exit as they run (the interpreter decodes a
//! rewritten word again), so nothing is decrypted ahead of the code. What leaves the EE --
//! syscalls, SIF RPC, the IOP's file server -- is answered in `machine.rs`; every instruction of
//! MAIN and DNAS.BIN is interpreted (`cpu.rs`, after eqoa-rust-client-vanilla's `dnas` crate).
//! No key, table or byte of the game is in this code.
//!
//! The loader's step after each inflate (zero the overlay's `.bss`, run its static constructors:
//! engine code) is where the image is taken, exactly as the inflate left it, and is not run.
//!
//! `overlays` checks the three inputs against the r0001 disc's digests before running anything
//! and the two images against theirs after (both from socom-unzipped's
//! `tools_py/disc_to_elf_expected.json`, facts about the disc), and keeps the images in the
//! platform cache directory so a later run reads them back (`cache_dir`).

mod cpu;
pub mod machine;

pub use cpu::{Cpu, Mem, Trap};
use machine::{Hook, Machine, Stand};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// MAIN's entry and `main` (crt0 runs between them).
const ENTRY: u32 = 0x0018_0008;
const MAIN: u32 = 0x001C_4CC0;
/// What `main` calls before anything touches the disc.
const SIF_INIT_RPC: u32 = 0x001A_6368;
const CD_INIT: u32 = 0x0018_EA98;
/// The loader's disc path (`0x1C5840` takes it when no memory card holds a package): 1 when
/// both overlays decoded, 0 when DNAS refused one (`jal 0x1C5DA0` twice, `s2`).
const LOAD_FROM_DISC: u32 = 0x001C_59C0;

/// MAIN's functions answered by `machine::Stand`, each identified from MAIN's code: the SIF RPC
/// layer (`sceSifBindRpc`'s retry loop and its "bind err" strings, ps2sdk's
/// `t_SifRpcClientData`), the file calls the loader makes on its `cdrom0:` paths (`0x181C90` and
/// `0x1C5EC0` open, seek, read and close through them), `_InitSys`'s search for kernel code to
/// patch (`0x1ACAE8` calls it; there is no kernel here), and the step after an inflate
/// (`0x1C5E84 jal 0x181D80 (image, len)`).
const STANDS: &[(u32, &str, Stand)] = &[
    (0x001A_6AA8, "sceSifBindRpc", Stand::SifBindRpc),
    (0x001A_6C78, "sceSifCallRpc", Stand::SifCallRpc),
    (0x001A_6E68, "sceSifCheckStatRpc", Stand::SifCheckStatRpc),
    (0x001A_7CC0, "sceOpen", Stand::Open),
    (0x001A_7F48, "sceClose", Stand::Close),
    (0x001A_80C8, "sceLseek", Stand::Lseek),
    (0x001A_8300, "sceRead", Stand::Read),
    (0x001A_C9D8, "_InitSys kernel patch search", Stand::Nothing),
    (0x0018_1D80, "overlay loaded", Stand::Loaded),
];

/// A file's size and SHA-256.
struct Pin {
    path: &'static str,
    size: usize,
    sha256: &'static str,
}

/// The r0001 disc's three files the boot reads.
const INPUTS: [Pin; 3] = [
    Pin {
        path: "SCUS_972.75",
        size: 874_792,
        sha256: "0172dc0bec19c83d1fe2d0fec0a290f41cc5d32efa14ed6859ca92773c05346c",
    },
    Pin {
        path: "OVERLAY/REL/DNAS.BIN",
        size: 667_136,
        sha256: "b205b68251723e554bc34a6afe5ef5cb37df2a688b0bcdd660c4f3f2845edafd",
    },
    Pin {
        path: "RUN/RAW/APACHE00.ZDB",
        size: 1_548_056,
        sha256: "9f9bab21544d02d5040a0f30af82de902d55cae66a4d255dfc93ecd62315e044",
    },
];

/// The two images it produces, in the loader's order.
const OUTPUTS: [Pin; 2] = [
    Pin {
        path: "ftscore",
        size: 2_233_472,
        sha256: "cf09a7fabaf59a1d68f01411bd1db9e859af054df1f2fbc4775d8c221785f836",
    },
    Pin {
        path: "zsealetc",
        size: 1_723_520,
        sha256: "cdb3fa8e707090ac879874e3987c6b7784808a4767e85d0e19fc6909d36549b1",
    },
];

#[derive(Debug)]
pub enum Error {
    Disc(iso::Error),
    /// A file is not the r0001 disc's (its size, its SHA-256).
    NotR0001 {
        file: &'static str,
        size: usize,
        sha256: String,
    },
    /// The interpreter stopped (a trap, something with no stand-in, the budget).
    Machine(machine::Error),
    /// The loader returned without both overlays: DNAS refused a package.
    Refused {
        loaded: usize,
    },
    /// An image the loader produced is not an MWo3 overlay for its slot.
    Image {
        name: &'static str,
        why: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Disc(e) => write!(f, "the disc: {e}"),
            Error::NotR0001 { file, size, sha256 } => {
                write!(
                    f,
                    "{file}: {size} bytes, sha256 {sha256}: not the SOCOM II r0001 disc's (SCUS-97275 v1.02)"
                )
            }
            Error::Machine(e) => write!(f, "{e}"),
            Error::Refused { loaded } => write!(f, "the disc's loader refused the overlay package ({loaded} of 2 overlays decoded)"),
            Error::Image { name, why } => write!(f, "{name}: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<machine::Error> for Error {
    fn from(e: machine::Error) -> Self {
        Error::Machine(e)
    }
}

impl From<iso::Error> for Error {
    fn from(e: iso::Error) -> Self {
        Error::Disc(e)
    }
}

/// An MWo3 overlay image: the bytes that load at `base`.
#[derive(Clone)]
pub struct Overlay {
    pub name: &'static str,
    pub base: u32,
    pub image: Vec<u8>,
}

impl Overlay {
    /// The bytes at guest address `va`, if the image holds them.
    pub fn at(&self, va: u32, len: usize) -> Option<&[u8]> {
        let off = va.checked_sub(self.base)? as usize;
        self.image.get(off..off.checked_add(len)?)
    }

    /// The header's text section, `[base + 0x40, base + 0x40 + text)`, as (address, bytes).
    pub fn text(&self) -> (u32, &[u8]) {
        let n = u32::from_le_bytes(self.image[0xC..0x10].try_into().unwrap()) as usize;
        (self.base + 0x40, &self.image[0x40..(0x40 + n).min(self.image.len())])
    }
}

pub struct Overlays {
    /// OVL1, `FTSCore.bin`, at 0x1E7000.
    pub ftscore: Overlay,
    /// OVL2, `ZSealEtc.bin`, at 0x4C5380.
    pub zsealetc: Overlay,
}

/// What a run did (for the tests' report).
pub struct Report {
    pub instructions: u64,
    /// Everything answered outside the interpreter, by name, and how often.
    pub calls: std::collections::BTreeMap<String, u64>,
}

fn sha256(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn check(pin: &Pin, b: &[u8]) -> Result<(), Error> {
    let d = sha256(b);
    if b.len() != pin.size || d != pin.sha256 {
        return Err(Error::NotR0001 {
            file: pin.path,
            size: b.len(),
            sha256: d,
        });
    }
    Ok(())
}

/// The two overlays off the disc: from the cache when a run has kept them, else decrypted
/// (about ten seconds) and kept. Refuses a disc that is not r0001 before running anything.
pub fn overlays<S: iso::Source>(disc: &mut iso::Iso<S>) -> Result<Overlays, Error> {
    overlays_cached(disc, cache_dir().as_deref())
}

/// `overlays` with the cache directory given (`None`: no cache, always decrypt).
pub fn overlays_cached<S: iso::Source>(disc: &mut iso::Iso<S>, cache: Option<&std::path::Path>) -> Result<Overlays, Error> {
    let mut files = Vec::new();
    for pin in &INPUTS {
        let b = disc.read(pin.path)?;
        check(pin, &b)?;
        files.push(b);
    }
    if let Some(dir) = cache
        && let Some(o) = cached(dir)
    {
        return Ok(o);
    }
    let (o, _) = decrypt(&files[0], &files[1], &files[2])?;
    for (pin, ovl) in OUTPUTS.iter().zip([&o.ftscore, &o.zsealetc]) {
        check(pin, &ovl.image)?;
    }
    if let Some(dir) = cache {
        to_cache(dir, &o);
    }
    Ok(o)
}

/// Runs the boot on these three files, unchecked: the images as the disc's code produced them,
/// checked only for being MWo3 overlays at their slots. `overlays` is the checked path; this is
/// for the tests' negative control (what the disc's own code does with a corrupted package).
pub fn decrypt(elf: &[u8], dnas: &[u8], zdb: &[u8]) -> Result<(Overlays, Report), Error> {
    let m = boot(elf, dnas, zdb, false)?;
    let report = Report {
        instructions: m.cpu.insns,
        calls: m.calls.clone(),
    };
    let mut images = m.loaded.into_iter();
    let mut take = |name: &'static str, base: u32, kind: u32| -> Result<Overlay, Error> {
        let (at, image) = images.next().ok_or(Error::Image {
            name,
            why: "not loaded".into(),
        })?;
        let word = |o: usize| image.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let why = if at != base {
            Some(format!("loaded at {at:#x}, not {base:#x}"))
        } else if image.get(..4) != Some(b"MWo3") || word(4) != Some(kind) || word(8) != Some(base) {
            Some("no MWo3 header for its slot".into())
        } else {
            None
        };
        match why {
            Some(why) => Err(Error::Image { name, why }),
            None => Ok(Overlay { name, base, image }),
        }
    };
    let ftscore = take("ftscore", 0x001E_7000, 1)?;
    let zsealetc = take("zsealetc", 0x004C_5380, 3)?;
    Ok((Overlays { ftscore, zsealetc }, report))
}

/// The machine after the loader returned (`trace`: each stand-in's call on stderr). The
/// profile of `machine::Machine::profile` is taken when `$OVERLAY_PROFILE` is set.
pub fn boot(elf: &[u8], dnas: &[u8], zdb: &[u8], trace: bool) -> Result<Machine, Error> {
    let files = vec![
        (INPUTS[1].path.to_string(), dnas.to_vec()),
        (INPUTS[2].path.to_string(), zdb.to_vec()),
    ];
    let mut m = Machine::new(elf, files).ok_or(Error::Image {
        name: "SCUS_972.75",
        why: "not an ELF".into(),
    })?;
    m.trace = trace;
    if std::env::var_os("OVERLAY_PROFILE").is_some() {
        m.profile = Some(Default::default());
    }
    for &(at, name, s) in STANDS {
        m.hook(at, name, Hook::Stand(s));
    }
    m.cpu.jump(ENTRY);
    m.run_to(MAIN)?;
    m.call(SIF_INIT_RPC, &[0])?;
    m.call(CD_INIT, &[0])?;
    let ok = m.call(LOAD_FROM_DISC, &[])? as u8;
    if ok != 1 || m.loaded.len() != 2 {
        return Err(Error::Refused { loaded: m.loaded.len() });
    }
    Ok(m)
}

/// Where decrypted overlays are kept between runs: `$SOCOM_CACHE`, else `socom2-rs/overlay` in the
/// platform's cache directory (`$XDG_CACHE_HOME` or `~/.cache`; `%LOCALAPPDATA%` on Windows;
/// `~/Library/Caches` on macOS). `None` when there is no such place.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SOCOM_CACHE") {
        return Some(PathBuf::from(d));
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Caches"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".cache")))
    };
    base.map(|b| b.join("socom2-rs").join("overlay"))
}

/// The cached images, each read back only if it still has its digest (else `None`: decrypt again).
pub fn cached(dir: &std::path::Path) -> Option<Overlays> {
    let read = |k: usize, base: u32| -> Option<Overlay> {
        let image = std::fs::read(dir.join(format!("{}.bin", OUTPUTS[k].path))).ok()?;
        check(&OUTPUTS[k], &image).ok()?;
        Some(Overlay {
            name: OUTPUTS[k].path,
            base,
            image,
        })
    };
    Some(Overlays {
        ftscore: read(0, 0x001E_7000)?,
        zsealetc: read(1, 0x004C_5380)?,
    })
}

/// Keeps the images (best effort: a cache that cannot be written only costs the next run time).
fn to_cache(dir: &std::path::Path, o: &Overlays) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    for ovl in [&o.ftscore, &o.zsealetc] {
        let tmp = dir.join(format!("{}.bin.{}", ovl.name, std::process::id()));
        if std::fs::write(&tmp, &ovl.image).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(format!("{}.bin", ovl.name)));
        }
    }
}
