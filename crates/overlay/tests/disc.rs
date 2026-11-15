//! The overlays the disc's own code decrypts, against the reference images
//! (`$SOCOM_OVERLAYS`, the port's env.sh's, else `../extracted/overlays` beside this repository:
//! `ftscore.bin` and `zsealetc.bin`, made by the decomp's `tools/decrypt_overlays.py`), byte for
//! byte; the cache; and the controls: a corrupted input refused, by the digest check before
//! anything runs and, with that check bypassed, by the disc's own DNAS code.
//!
//! SKIPs without the disc (`$SOCOM_ISO`, the port's env.sh's, else `run/socom.iso`) or the
//! references. Nothing here is game data: every byte compared is read at run time.

use std::path::PathBuf;
use std::time::Instant;

fn references() -> Option<(Vec<u8>, Vec<u8>)> {
    let dir = oracle::var("SOCOM_OVERLAYS")
        .map(PathBuf::from)
        .unwrap_or_else(|| oracle::repo().join("../extracted/overlays"));
    let read = |n: &str| std::fs::read(dir.join(n)).ok();
    match (read("ftscore.bin"), read("zsealetc.bin")) {
        (Some(a), Some(b)) => Some((a, b)),
        _ => {
            eprintln!("SKIP: no reference overlays in {} ($SOCOM_OVERLAYS)", dir.display());
            None
        }
    }
}

fn inputs(disc: &mut iso::Iso) -> [Vec<u8>; 3] {
    ["SCUS_972.75", "OVERLAY/REL/DNAS.BIN", "RUN/RAW/APACHE00.ZDB"].map(|p| disc.read(p).unwrap_or_else(|e| panic!("{p}: {e}")))
}

/// The first byte where two images differ.
fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or((a.len() != b.len()).then(|| a.len().min(b.len())))
}

fn same(what: &str, got: &[u8], want: &[u8]) {
    assert!(
        got == want,
        "{what}: {} bytes where the reference has {}, first difference at {:?}",
        got.len(),
        want.len(),
        first_difference(got, want)
    );
}

/// A scratch directory under the target directory, emptied.
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_disc_s_code_decrypts_both_overlays_byte_for_byte() {
    let (Some(mut disc), Some((fts, zse))) = (oracle::disc(), references()) else {
        return;
    };
    let [elf, dnas, zdb] = inputs(&mut disc);
    let t = Instant::now();
    let (o, report) = overlay::decrypt(&elf, &dnas, &zdb).unwrap_or_else(|e| panic!("{e}"));
    let secs = t.elapsed().as_secs_f64();
    same("ftscore", &o.ftscore.image, &fts);
    same("zsealetc", &o.zsealetc.image, &zse);
    assert_eq!((o.ftscore.base, o.zsealetc.base), (0x001E_7000, 0x004C_5380));
    // OVL1's text ends in VU1 microcode, at 0x3DBFF8 (docs/storage.md): the header's text
    let (at, text) = o.ftscore.text();
    assert!(
        at == 0x001E_7040 && at as usize + text.len() == 0x003D_BFF8,
        "ftscore text {at:#x}+{:#x}",
        text.len()
    );
    eprintln!(
        "decrypted: {} instructions interpreted in {secs:.1} s ({:.0} M/s)",
        report.instructions,
        report.instructions as f64 / secs / 1e6
    );
    for (k, v) in &report.calls {
        eprintln!("{v:>8} {k}");
    }
}

#[test]
fn the_cache_is_written_and_read_back_and_refused_when_wrong() {
    let (Some(mut disc), Some((fts, zse))) = (oracle::disc(), references()) else {
        return;
    };
    let dir = scratch("overlay-cache");
    let t = Instant::now();
    let o = overlay::overlays_cached(&mut disc, Some(&dir)).unwrap_or_else(|e| panic!("{e}"));
    let first = t.elapsed().as_secs_f64();
    same("ftscore", &o.ftscore.image, &fts);
    same("zsealetc", &o.zsealetc.image, &zse);
    same("cached ftscore", &std::fs::read(dir.join("ftscore.bin")).unwrap(), &fts);
    same("cached zsealetc", &std::fs::read(dir.join("zsealetc.bin")).unwrap(), &zse);
    let t = Instant::now();
    let o = overlay::overlays_cached(&mut disc, Some(&dir)).unwrap_or_else(|e| panic!("{e}"));
    let second = t.elapsed().as_secs_f64();
    same("ftscore from the cache", &o.ftscore.image, &fts);
    assert!(second < 2.0, "the cached run took {second:.1} s");
    eprintln!("first run {first:.1} s, cached {second:.2} s");
    // a cached image no longer its digest is not served
    let p = dir.join("zsealetc.bin");
    let mut b = std::fs::read(&p).unwrap();
    b[0x1000] ^= 1;
    std::fs::write(&p, &b).unwrap();
    assert!(overlay::cached(&dir).is_none(), "a corrupted cache was read back");
}

/// The disc with one byte of one file XORed, as an ISO source.
struct Flipped {
    file: std::fs::File,
    at: u64,
}

impl iso::Source for Flipped {
    fn size(&mut self) -> std::io::Result<u64> {
        iso::Source::size(&mut self.file)
    }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        iso::Source::read_at(&mut self.file, off, buf)?;
        if (off..off + buf.len() as u64).contains(&self.at) {
            buf[(self.at - off) as usize] ^= 0x01;
        }
        Ok(())
    }
}

#[test]
fn a_corrupted_input_is_refused_before_anything_runs() {
    let Some(disc) = oracle::disc() else { return };
    let path = oracle::var("SOCOM_ISO")
        .map(PathBuf::from)
        .unwrap_or_else(|| oracle::repo().join("run/socom.iso"));
    for file in ["SCUS_972.75", "OVERLAY/REL/DNAS.BIN", "RUN/RAW/APACHE00.ZDB"] {
        let e = disc.find(file).unwrap();
        let at = e.lba as u64 * 2048 + e.size as u64 / 2;
        let mut bad = iso::Iso::from_source(Flipped {
            file: std::fs::File::open(&path).unwrap(),
            at,
        })
        .unwrap();
        let t = Instant::now();
        match overlay::overlays_cached(&mut bad, None) {
            Err(overlay::Error::NotR0001 { file: f, .. }) => assert_eq!(f, file),
            Err(e) => panic!("{file}: refused, but as {e}"),
            Ok(_) => panic!("{file}: a corrupted file was accepted"),
        }
        assert!(t.elapsed().as_secs_f64() < 2.0, "{file}: the refusal ran the boot");
    }
}

#[test]
fn a_corrupted_package_is_refused_by_the_disc_s_own_code() {
    let Some(mut disc) = oracle::disc() else { return };
    let [elf, dnas, zdb] = inputs(&mut disc);
    // one bit in the middle of ftscore's encrypted body (its ZDB entry: 0x158.., 855,920 bytes)
    let mut bad = zdb.clone();
    bad[0x158 + 855_920 / 2] ^= 0x01;
    match overlay::decrypt(&elf, &dnas, &bad) {
        Err(overlay::Error::Refused { loaded }) => eprintln!("refused by DNAS ({loaded} of 2 loaded)"),
        Err(e) => panic!("refused, but not by the loader: {e}"),
        Ok(_) => panic!("a corrupted package decrypted"),
    }
}
